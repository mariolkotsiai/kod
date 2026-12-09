//! Tauri IPC commands. A command is callable from the webview only if it is listed in BOTH
//! `build.rs` (AppManifest) and `capabilities/default.json`; anything else is denied by the ACL.

use crate::core::archive_io::resolve_restore_path;
use crate::core::device_pool::{DevicePool, DiscoveredUsbDevice, SlotStatus};
use crate::core::exec::open_folder;
use crate::core::pal::{
    BackupMode, BackupResult, DeviceSlot, DiagnosticsReport, PalError, Platform, RestoreMode,
    RestoreResult,
};
use crate::protocols::android::discovery::{
    adb_tool_info, list_adb_devices, AdbDevice, AdbState, AdbToolInfo, MarketNames,
};
use crate::protocols::android::AndroidDevice;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use zeroize::Zeroizing;

pub struct AppState {
    pub pool: Arc<DevicePool>,
    /// Commercial names of the Android phones seen so far ("POCO F6").
    pub market_names: MarketNames,
}

fn map_slot(slot_idx: u8) -> Result<DeviceSlot, String> {
    match slot_idx {
        0 => Ok(DeviceSlot::Slot0),
        1 => Ok(DeviceSlot::Slot1),
        _ => Err("Invalid device slot: expected 0 or 1".to_string()),
    }
}

/// `<app data dir>/backups`: writable for installed apps, independent of the working directory.
/// `Manager` must be in scope for `app.path()`.
fn backups_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("backups"))
        .map_err(|e| format!("Cannot resolve the application data directory: {e}"))
}

// NOTE: not in build.rs / capabilities (the frontend does not use it), so the webview cannot call it.
// To expose it: add "scan_usb" to build.rs and "allow-scan-usb" to capabilities/default.json.
#[tauri::command]
pub async fn scan_usb() -> Result<Vec<DiscoveredUsbDevice>, String> {
    // Was a sync command doing blocking libusb I/O; the async variant uses spawn_blocking.
    DevicePool::scan_usb_devices_async()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_slots(state: State<'_, AppState>) -> Result<Vec<SlotStatus>, String> {
    Ok(state.pool.list_slots().await)
}

#[tauri::command]
pub async fn run_diagnostics(
    state: State<'_, AppState>,
    slot_idx: u8,
) -> Result<DiagnosticsReport, String> {
    let slot = map_slot(slot_idx)?;
    // One operation at a time per slot; the guard is held until the function returns. Taken
    // before `get_device`, so `detach_slot` cannot remove the phone between the two steps.
    let _guard = state.pool.lock_slot(slot).await;
    let device = state
        .pool
        .get_device(slot)
        .await
        .map_err(|e| e.to_string())?;
    device.get_diagnostics().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn run_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    slot_idx: u8,
    mode: BackupMode,
    passphrase: String,
) -> Result<BackupResult, String> {
    // Wipe our copy of the passphrase when this command returns.
    let passphrase = Zeroizing::new(passphrase);
    let slot = map_slot(slot_idx)?;
    let out_dir = backups_dir(&app)?;
    let _guard = state.pool.lock_slot(slot).await;
    let device = state
        .pool
        .get_device(slot)
        .await
        .map_err(|e| e.to_string())?;
    device
        .backup(mode, passphrase.as_str(), &out_dir)
        .await
        .map_err(|e| e.to_string())
}

/// Where backups are written, for the UI ("Where are my backups?").
#[tauri::command]
pub async fn backups_location(app: AppHandle) -> Result<String, String> {
    backups_dir(&app).map(|dir| dir.display().to_string())
}

/// Opens the backups folder in File Explorer, creating it first when no backup exists yet. The
/// folder is decided here: the webview cannot pass a path.
#[tauri::command]
pub async fn open_backups_folder(app: AppHandle) -> Result<(), String> {
    let dir = backups_dir(&app)?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Cannot create the backups folder: {e}"))?;
    open_folder(&dir).map_err(|e| format!("Cannot open File Explorer: {e}"))
}

#[tauri::command]
pub async fn run_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    slot_idx: u8,
    backup_path: PathBuf,
    mode: RestoreMode,
    passphrase: String,
    expected_sha256: Option<String>, // from the UI; enables whole-file integrity check
) -> Result<RestoreResult, String> {
    let passphrase = Zeroizing::new(passphrase);
    let slot = map_slot(slot_idx)?;

    // Confine the path to the backups dir, require the .ombackup extension, cap the size.
    // The webview can no longer make the backend read arbitrary files.
    let safe_path = resolve_restore_path(&backups_dir(&app)?, &backup_path)
        .await
        .map_err(|e| e.to_string())?;
    let _guard = state.pool.lock_slot(slot).await;
    let device = state
        .pool
        .get_device(slot)
        .await
        .map_err(|e| e.to_string())?;
    device
        .restore(
            safe_path,
            mode,
            passphrase.as_str(),
            expected_sha256.as_deref(),
        )
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- connecting Android phones

/// One phone that adb lists, plus the slot it is attached to (if any).
#[derive(Debug, Clone, Serialize)]
pub struct AndroidCandidate {
    pub serial: String,
    pub state: AdbState,
    /// Name to show: the commercial name ("POCO F6") when the phone reports one, otherwise adb's
    /// model ("24069PC21G").
    pub model: Option<String>,
    pub attached_slot: Option<DeviceSlot>,
}

/// Result of [`scan_android`].
#[derive(Debug, Clone, Serialize)]
pub struct AndroidScan {
    /// `None` = adb is not installed (or not on the lookup path); `devices` is then empty.
    pub adb: Option<AdbToolInfo>,
    pub devices: Vec<AndroidCandidate>,
}

/// Marks which listed phones already occupy a slot (matched by serial, Android slots only).
fn with_attached_slots(found: Vec<AdbDevice>, slots: &[SlotStatus]) -> Vec<AndroidCandidate> {
    found
        .into_iter()
        .map(|d| {
            let attached_slot = slots
                .iter()
                .find(|s| {
                    s.platform == Some(Platform::Android)
                        && s.device_id.as_deref() == Some(d.serial.as_str())
                })
                .map(|s| s.slot);
            AndroidCandidate {
                serial: d.serial,
                state: d.state,
                model: d.model,
                attached_slot,
            }
        })
        .collect()
}

/// What the user has to do for a phone that cannot be attached yet.
fn not_ready_message(state: AdbState) -> &'static str {
    match state {
        AdbState::Device => "The phone is ready",
        AdbState::Unauthorized => {
            "Unlock the phone and accept \"Allow USB debugging?\" for this computer"
        }
        AdbState::Offline => "The phone does not respond: unplug the cable and connect it again",
        AdbState::NoPermissions => "This computer does not allow access to the phone's USB device",
        AdbState::NotBootedNormally => {
            "Start the phone normally (it is in recovery or bootloader mode)"
        }
        AdbState::Unknown => "The phone is in a state KOD does not support",
    }
}

/// Lists the Android phones adb sees right now. Polled by the UI every few seconds.
#[tauri::command]
pub async fn scan_android(state: State<'_, AppState>) -> Result<AndroidScan, String> {
    let adb = match adb_tool_info().await {
        Ok(info) => info,
        Err(PalError::ToolNotFound(_)) => {
            return Ok(AndroidScan {
                adb: None,
                devices: Vec::new(),
            })
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut found = list_adb_devices().await.map_err(|e| e.to_string())?;
    // Only an authorized phone answers shell commands.
    for device in found.iter_mut().filter(|d| d.state == AdbState::Device) {
        if let Some(name) = state.market_names.get(&device.serial).await {
            device.model = Some(name);
        }
    }
    let slots = state.pool.list_slots().await;
    Ok(AndroidScan {
        adb: Some(adb),
        devices: with_attached_slots(found, &slots),
    })
}

/// Puts an authorized Android phone into a free slot and returns the new slot list.
///
/// The webview only names the phone: the serial must appear in adb's own list right now, in the
/// `device` (authorized) state, so a page can never attach a phone the user has not approved.
#[tauri::command]
pub async fn attach_android(
    state: State<'_, AppState>,
    serial: String,
    slot_idx: u8,
) -> Result<Vec<SlotStatus>, String> {
    let slot = map_slot(slot_idx)?;
    let listed = list_adb_devices()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|d| d.serial == serial)
        .ok_or_else(|| "This phone is no longer connected".to_string())?;
    if listed.state != AdbState::Device {
        return Err(not_ready_message(listed.state).to_string());
    }

    // Usually already known from the last scan, so the phone is not asked again.
    let name = state
        .market_names
        .get(&listed.serial)
        .await
        .or(listed.model);
    let device = AndroidDevice::new(listed.serial, slot, None).with_model(name);
    state
        .pool
        .attach_device(Arc::new(device))
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.pool.list_slots().await)
}

/// Frees a slot (the phone itself is not touched) and returns the new slot list.
/// Waits until an operation that is running on that slot has finished.
#[tauri::command]
pub async fn detach_slot(
    state: State<'_, AppState>,
    slot_idx: u8,
) -> Result<Vec<SlotStatus>, String> {
    let slot = map_slot(slot_idx)?;
    let _guard = state.pool.lock_slot(slot).await;
    state
        .pool
        .detach_slot(slot)
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.pool.list_slots().await)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `map_slot` είναι το μόνο φίλτρο ανάμεσα στο index του webview και το pool.
    #[test]
    fn map_slot_accepts_only_zero_and_one() {
        assert_eq!(map_slot(0), Ok(DeviceSlot::Slot0));
        assert_eq!(map_slot(1), Ok(DeviceSlot::Slot1));
        for bad in [2u8, 3, 127, 255] {
            assert!(map_slot(bad).is_err(), "slot index {bad} must be rejected");
        }
    }

    fn slot(slot: DeviceSlot, id: Option<&str>, platform: Option<Platform>) -> SlotStatus {
        SlotStatus {
            slot,
            occupied: id.is_some(),
            device_id: id.map(str::to_string),
            platform,
            display_name: None,
        }
    }

    fn found(serial: &str) -> AdbDevice {
        AdbDevice {
            serial: serial.to_string(),
            state: AdbState::Device,
            model: None,
        }
    }

    #[test]
    fn attached_slots_match_android_serials_only() {
        let slots = [
            slot(DeviceSlot::Slot0, Some("SAME-ID"), Some(Platform::Apple)),
            slot(DeviceSlot::Slot1, Some("PHONE-B"), Some(Platform::Android)),
        ];
        let result = with_attached_slots(
            vec![found("SAME-ID"), found("PHONE-B"), found("PHONE-C")],
            &slots,
        );
        let attached: Vec<Option<DeviceSlot>> = result.iter().map(|c| c.attached_slot).collect();
        // An iPhone with the same ID string does not count as this Android phone.
        assert_eq!(attached, vec![None, Some(DeviceSlot::Slot1), None]);
    }

    #[test]
    fn every_state_that_blocks_attaching_has_a_message() {
        for state in [
            AdbState::Unauthorized,
            AdbState::Offline,
            AdbState::NoPermissions,
            AdbState::NotBootedNormally,
            AdbState::Unknown,
        ] {
            assert!(!not_ready_message(state).is_empty());
        }
    }
}
