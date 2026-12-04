//! Finding Android phones with `adb devices -l`, their commercial names, and reading which `adb`
//! the computer runs.
//!
//! The parsers are pure functions so they can be tested without a phone or `adb`.

use super::executor::{run_adb_timeout, validate_serial};
use crate::core::exec::exec;
use crate::core::pal::PalError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;
use tokio::sync::Mutex;

/// The first `adb` call may also start the adb server in the background, which takes a moment.
const ADB_LIST_TIMEOUT: Duration = Duration::from_secs(15);
const ADB_VERSION_TIMEOUT: Duration = Duration::from_secs(10);
/// Reading one property is quick; the UI scan waits for it, so do not wait long.
const GETPROP_TIMEOUT: Duration = Duration::from_secs(5);
/// Names come from the phone: keep them short before they reach the UI.
const MAX_NAME_CHARS: usize = 64;
/// Android property with the commercial name, e.g. "POCO F6" where adb reports "24069PC21G".
/// Xiaomi, Redmi and POCO phones set it; on other phones it may be empty (adb's model is shown then).
const MARKET_NAME_PROP: &str = "ro.product.marketname";
/// More phones than this in one session is unusual: the remembered names are then forgotten.
const MAX_REMEMBERED_NAMES: usize = 32;
/// Line that `adb devices` prints before the device list.
const LIST_HEADER: &str = "List of devices attached";

/// Connection state of a phone as `adb devices` reports it, grouped by what the user must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdbState {
    /// Authorized and ready (`device`).
    Device,
    /// The phone has not accepted this computer yet: "Allow USB debugging?" is open or was
    /// dismissed (`unauthorized`, `authorizing`).
    Unauthorized,
    /// Visible on USB but not answering (`offline`, `connecting`).
    Offline,
    /// The operating system does not allow access to the USB device (`no permissions`).
    NoPermissions,
    /// The phone is not started normally: recovery, sideload, rescue or bootloader.
    NotBootedNormally,
    /// A state this version of KOD does not know.
    Unknown,
}

impl AdbState {
    /// Maps the state word(s) printed by adb. `next` is the word after `word`.
    fn parse(word: &str, next: Option<&str>) -> Self {
        match (word, next) {
            ("device", _) => AdbState::Device,
            ("unauthorized" | "authorizing", _) => AdbState::Unauthorized,
            ("offline" | "connecting", _) => AdbState::Offline,
            ("no", Some("permissions")) => AdbState::NoPermissions,
            ("recovery" | "sideload" | "rescue" | "bootloader", _) => AdbState::NotBootedNormally,
            _ => AdbState::Unknown,
        }
    }
}

/// One phone listed by `adb devices -l`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdbDevice {
    /// Already checked with [`validate_serial`]; safe to pass to `adb -s`.
    pub serial: String,
    pub state: AdbState,
    /// Model name reported by the phone, e.g. "Pixel 8" (adb prints it as `model:Pixel_8`).
    pub model: Option<String>,
}

/// Which `adb` runs and where it is installed (shown in the UI, see SECURITY.md lookup order).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdbToolInfo {
    /// Platform-Tools version, e.g. "37.0.3-14500000".
    pub version: Option<String>,
    /// Full path of the `adb` executable that ran.
    pub path: Option<String>,
}

/// Turns a name from the phone (adb's `model:` value or the commercial name) into display text:
/// `_` back to spaces, only plain characters, at most [`MAX_NAME_CHARS`]. `None` when nothing is
/// left.
fn clean_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| if c == '_' { ' ' } else { c })
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '.' | '+' | '(' | ')'))
        .take(MAX_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Parses one device line: `<serial> <state> [key:value ...]`.
fn parse_device_line(line: &str) -> Option<AdbDevice> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let (serial, word) = (*tokens.first()?, *tokens.get(1)?);
    let state = AdbState::parse(word, tokens.get(2).copied());

    if validate_serial(serial).is_err() {
        // e.g. "????????????" or "(no serial number)": adb cannot address such a phone with -s.
        tracing::warn!("ignoring an adb device line with an unusable serial");
        return None;
    }

    // Only the key:value pairs after the state carry details; "no permissions (...)" is free text.
    let model = match state {
        AdbState::NoPermissions => None,
        _ => tokens[2..]
            .iter()
            .find_map(|t| t.strip_prefix("model:"))
            .and_then(clean_name),
    };

    Some(AdbDevice {
        serial: serial.to_string(),
        state,
        model,
    })
}

/// Parses `adb devices -l` output. Everything before the `List of devices attached` header
/// (for example "* daemon not running; starting now ...") is ignored, so those lines can never be
/// mistaken for a device.
pub fn parse_adb_devices(raw: &str) -> Vec<AdbDevice> {
    let mut lines = raw.lines();
    if !lines.by_ref().any(|line| line.trim() == LIST_HEADER) {
        return Vec::new();
    }
    lines.filter_map(parse_device_line).collect()
}

/// Parses `adb version` output (`Version <x>` and `Installed as <path>` lines).
pub fn parse_adb_version(raw: &str) -> AdbToolInfo {
    let value_after = |prefix: &str| {
        raw.lines()
            .find_map(|line| line.trim().strip_prefix(prefix))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    AdbToolInfo {
        version: value_after("Version ")
            .and_then(|v| v.split_whitespace().next().map(str::to_string)),
        path: value_after("Installed as "),
    }
}

/// Lists the phones adb can see right now, in every state.
/// Returns [`PalError::ToolNotFound`] when adb is not installed.
pub async fn list_adb_devices() -> Result<Vec<AdbDevice>, PalError> {
    let out = exec("adb", &["devices", "-l"], ADB_LIST_TIMEOUT).await?;
    Ok(parse_adb_devices(&out))
}

/// Reads the version and location of the `adb` that KOD runs.
/// Returns [`PalError::ToolNotFound`] when adb is not installed.
pub async fn adb_tool_info() -> Result<AdbToolInfo, PalError> {
    let out = exec("adb", &["version"], ADB_VERSION_TIMEOUT).await?;
    Ok(parse_adb_version(&out))
}

/// Asks an authorized phone for its commercial name (`getprop ro.product.marketname`).
/// `Ok(None)` when the phone does not set it (getprop then prints an empty line).
async fn read_market_name(serial: &str) -> Result<Option<String>, PalError> {
    let out = run_adb_timeout(
        serial,
        &["shell", "getprop", MARKET_NAME_PROP],
        GETPROP_TIMEOUT,
    )
    .await?;
    Ok(clean_name(&out))
}

/// Commercial names already read from phones, by serial. The UI scans every few seconds, so each
/// phone is asked only once per session.
#[derive(Default)]
pub struct MarketNames {
    known: Mutex<HashMap<String, Option<String>>>,
}

impl MarketNames {
    /// The commercial name of an authorized phone ("POCO F6"), or `None` when it has none.
    /// A phone that could not be asked (e.g. it dropped off USB) is asked again next time.
    pub async fn get(&self, serial: &str) -> Option<String> {
        self.get_or_read(
            serial,
            |serial| async move { read_market_name(&serial).await },
        )
        .await
    }

    /// [`Self::get`] with the phone query passed in, so the remembering can be tested without one.
    async fn get_or_read<F, Fut>(&self, serial: &str, read: F) -> Option<String>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = Result<Option<String>, PalError>>,
    {
        if let Some(name) = self.known.lock().await.get(serial) {
            return name.clone();
        }
        // The lock is not held while the phone is asked: that can take seconds.
        match read(serial.to_string()).await {
            Ok(name) => {
                let mut known = self.known.lock().await;
                if known.len() >= MAX_REMEMBERED_NAMES {
                    known.clear();
                }
                known.insert(serial.to_string(), name.clone());
                name
            }
            Err(e) => {
                tracing::debug!(error = %e, "could not read the phone's commercial name");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn parses_devices_in_every_state() {
        let raw = "\
* daemon not running; starting now at tcp:5037
* daemon started successfully
List of devices attached
R58M12345AB            device usb:1-1 product:beyond1lteeea model:SM_G973F device:beyond1 transport_id:1
0123456789ABCDEF       unauthorized usb:1-2 transport_id:3
emulator-5554          offline transport_id:4
192.168.1.5:5555       device product:panther model:Pixel_7 device:panther transport_id:5
ZY22ABCDEF             no permissions (user in plugdev group; are your udev rules wrong?); see [http://developer.android.com/tools/device.html]
ABC123                 recovery usb:1-4 transport_id:6
XYZ789                 something-new
";
        let devices = parse_adb_devices(raw);
        let summary: Vec<(&str, AdbState, Option<&str>)> = devices
            .iter()
            .map(|d| (d.serial.as_str(), d.state, d.model.as_deref()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("R58M12345AB", AdbState::Device, Some("SM G973F")),
                ("0123456789ABCDEF", AdbState::Unauthorized, None),
                ("emulator-5554", AdbState::Offline, None),
                ("192.168.1.5:5555", AdbState::Device, Some("Pixel 7")),
                ("ZY22ABCDEF", AdbState::NoPermissions, None),
                ("ABC123", AdbState::NotBootedNormally, None),
                ("XYZ789", AdbState::Unknown, None),
            ]
        );
    }

    #[test]
    fn parses_real_adb_devices_output() {
        // Real `adb devices -l` output of adb 37.0.3 on Windows 11 with a POCO F6 (Android 16),
        // 2026-12-04. Serial replaced (same length, same spacing); line endings not captured.
        let raw = "List of devices attached\n\
                   0a1b2c3d               device product:peridot_global model:24069PC21G device:peridot transport_id:2\n\
                   \n";
        assert_eq!(
            parse_adb_devices(raw),
            vec![AdbDevice {
                serial: "0a1b2c3d".to_string(),
                state: AdbState::Device,
                model: Some("24069PC21G".to_string()),
            }]
        );
    }

    #[test]
    fn plain_tab_separated_output_also_parses() {
        let raw = "List of devices attached\r\nR58M12345AB\tdevice\r\n\r\n";
        assert_eq!(
            parse_adb_devices(raw),
            vec![AdbDevice {
                serial: "R58M12345AB".to_string(),
                state: AdbState::Device,
                model: None,
            }]
        );
    }

    #[test]
    fn nothing_before_the_header_counts_as_a_device() {
        // No header at all (e.g. an error message): no devices, even if a line looks like one.
        assert!(parse_adb_devices("adb server version (41) doesn't match; killing...").is_empty());
        assert!(parse_adb_devices("abc device\n").is_empty());
        assert!(parse_adb_devices("").is_empty());
        // Header only: an empty list.
        assert!(parse_adb_devices("List of devices attached\n\n").is_empty());
    }

    #[test]
    fn unusable_serials_are_skipped() {
        let raw = "List of devices attached\n\
                   ????????????           no permissions\n\
                   (no serial number)     device\n\
                   $(id)                  device\n\
                   GOOD-1                 device\n";
        let serials: Vec<String> = parse_adb_devices(raw)
            .into_iter()
            .map(|d| d.serial)
            .collect();
        assert_eq!(serials, vec!["GOOD-1".to_string()]);
    }

    #[test]
    fn model_names_are_cleaned_and_capped() {
        assert_eq!(clean_name("Pixel_8_Pro").as_deref(), Some("Pixel 8 Pro"));
        assert_eq!(clean_name("<script>").as_deref(), Some("script"));
        assert_eq!(clean_name("___"), None);
        assert_eq!(clean_name(""), None);
        let long = "A".repeat(500);
        assert_eq!(clean_name(&long).map(|m| m.len()), Some(MAX_NAME_CHARS));
    }

    #[test]
    fn getprop_output_becomes_a_display_name() {
        // getprop prints the value and a line end; real spaces stay spaces.
        assert_eq!(clean_name("POCO F6\r\n").as_deref(), Some("POCO F6"));
        assert_eq!(
            clean_name("Redmi Note 13 Pro+\n").as_deref(),
            Some("Redmi Note 13 Pro+")
        );
        // An unset property prints an empty line: no name.
        assert_eq!(clean_name("\n"), None);
        // Characters outside the plain set are dropped, never shown.
        assert_eq!(
            clean_name("POCO\u{1b}[31m F6").as_deref(),
            Some("POCO31m F6")
        );
    }

    /// A stand-in for the phone: counts how often it is asked and gives `answer`.
    async fn ask(
        names: &MarketNames,
        serial: &str,
        asked: &AtomicUsize,
        answer: Result<Option<&str>, ()>,
    ) -> Option<String> {
        names
            .get_or_read(serial, |_| async move {
                asked.fetch_add(1, Ordering::SeqCst);
                answer
                    .map(|name| name.map(str::to_string))
                    .map_err(|()| PalError::Disconnected("x".to_string()))
            })
            .await
    }

    #[tokio::test]
    async fn each_phone_is_asked_for_its_name_once() {
        let names = MarketNames::default();
        let asked = AtomicUsize::new(0);
        for _ in 0..3 {
            let name = ask(&names, "0a1b2c3d", &asked, Ok(Some("POCO F6"))).await;
            assert_eq!(name.as_deref(), Some("POCO F6"));
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);

        // "No name" is remembered too, so a phone without one is not asked on every scan.
        assert_eq!(ask(&names, "PIXEL-1", &asked, Ok(None)).await, None);
        assert_eq!(ask(&names, "PIXEL-1", &asked, Ok(None)).await, None);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_failed_question_is_asked_again() {
        let names = MarketNames::default();
        let asked = AtomicUsize::new(0);
        assert_eq!(ask(&names, "0a1b2c3d", &asked, Err(())).await, None);
        let name = ask(&names, "0a1b2c3d", &asked, Ok(Some("POCO F6"))).await;
        assert_eq!(name.as_deref(), Some("POCO F6"));
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn remembered_names_stay_bounded() {
        let names = MarketNames::default();
        let asked = AtomicUsize::new(0);
        for i in 0..(MAX_REMEMBERED_NAMES * 2 + 1) {
            ask(&names, &format!("PHONE-{i}"), &asked, Ok(Some("X"))).await;
        }
        assert!(names.known.lock().await.len() <= MAX_REMEMBERED_NAMES);
    }

    #[test]
    fn parses_adb_version_output() {
        // Real output of Platform-Tools 37.0.3 on Windows 11 (2026-12-01), install path shortened.
        let raw = "Android Debug Bridge version 1.0.41\r\n\
                   Version 37.0.3-16887417\r\n\
                   Installed as C:\\Tools\\platform-tools\\adb.exe\r\n\
                   Running on Windows 10.0.26200\r\n";
        assert_eq!(
            parse_adb_version(raw),
            AdbToolInfo {
                version: Some("37.0.3-16887417".to_string()),
                path: Some("C:\\Tools\\platform-tools\\adb.exe".to_string()),
            }
        );
        // Unknown shapes give "unknown", never an error or a guess.
        assert_eq!(parse_adb_version("something else"), AdbToolInfo::default());
    }
}
