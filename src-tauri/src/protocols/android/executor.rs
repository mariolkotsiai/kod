use super::server::note_adb_stderr;
use crate::core::exec::{exec, exec_raw, ExecOutput, DEFAULT_TIMEOUT};
use crate::core::pal::PalError;
use std::time::Duration;

const FASTBOOT_TIMEOUT: Duration = Duration::from_secs(15);
const ADB_DEVICES_TIMEOUT: Duration = Duration::from_secs(10);

/// Validates serial numbers so only safe alphanumeric, dash, underscore, dot, or colon chars pass.
/// (`:` is needed for network adb serials like `192.168.1.5:5555`; never put a serial into a file
/// name without `archive_io::sanitize_component`.)
pub fn validate_serial(serial: &str) -> Result<&str, PalError> {
    if serial.is_empty() || serial.len() > 128 {
        return Err(PalError::Transport(
            "Invalid or empty device serial".to_string(),
        ));
    }
    let valid = serial
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'));
    if !valid {
        return Err(PalError::Transport(
            "Serial contains disallowed characters".to_string(),
        ));
    }
    Ok(serial)
}

/// Runs `adb <args...>` without a shell. Every adb command of KOD goes through here, so KOD
/// notices when one of them started the adb server (see [`super::server`]).
async fn exec_adb(args: &[&str], limit: Duration) -> Result<ExecOutput, PalError> {
    let out = exec_raw("adb", args, limit).await?;
    note_adb_stderr(&out.stderr);
    Ok(out)
}

/// Executes `adb <args...>` for commands without a phone (`devices`, `version`) and returns
/// stdout. A non-zero exit status is an error; raw stderr is logged at debug level only and never
/// forwarded to the UI.
pub async fn run_adb_command(args: &[&str], limit: Duration) -> Result<String, PalError> {
    let out = exec_adb(args, limit).await?;
    if !out.success {
        tracing::debug!(stderr = %out.stderr, "adb exited with failure");
        return Err(PalError::Transport(
            "adb exited with a non-zero status".to_string(),
        ));
    }
    Ok(out.stdout)
}

/// Executes `adb -s <serial> <args...>` without a shell, with the default timeout.
pub async fn run_adb(serial: &str, args: &[&str]) -> Result<String, PalError> {
    run_adb_timeout(serial, args, DEFAULT_TIMEOUT).await
}

/// Executes `adb -s <serial> <args...>` without a shell and a caller-chosen timeout.
pub async fn run_adb_timeout(
    serial: &str,
    args: &[&str],
    limit: Duration,
) -> Result<String, PalError> {
    let clean_serial = validate_serial(serial)?;

    // Discrete arguments only (no shell on the host). Note: `adb shell <args>` is re-parsed by the
    // device shell, so never pass user-controlled strings after "shell".
    let mut full: Vec<&str> = Vec::with_capacity(args.len() + 2);
    full.push("-s");
    full.push(clean_serial);
    full.extend_from_slice(args);

    let out = exec_adb(&full, limit).await?;
    if out.success {
        return Ok(out.stdout);
    }
    // Raw stderr is logged at debug level only; it is never forwarded to the UI.
    tracing::debug!(stderr = %out.stderr, "adb exited with failure");
    if adb_reports_device_missing(&out.stderr, clean_serial) {
        return Err(PalError::Disconnected(clean_serial.to_string()));
    }
    Err(PalError::Transport(
        "adb exited with a non-zero status".to_string(),
    ))
}

/// True when adb's stderr says the phone with `serial` is not connected (any more), e.g.
/// `adb.exe: device '0a1b2c3d' not found` (adb 37.0.3 on Windows; the prefix is the program name).
fn adb_reports_device_missing(stderr: &str, serial: &str) -> bool {
    let needle = format!("device '{serial}' not found");
    stderr
        .lines()
        .any(|line| line.trim_end().ends_with(&needle))
}

/// Executes `fastboot -s <serial> <args...>` without a shell, with a hard timeout.
pub async fn run_fastboot(serial: &str, args: &[&str]) -> Result<String, PalError> {
    let clean_serial = validate_serial(serial)?;

    let mut full: Vec<&str> = Vec::with_capacity(args.len() + 2);
    full.push("-s");
    full.push(clean_serial);
    full.extend_from_slice(args);

    exec("fastboot", &full, FASTBOOT_TIMEOUT).await
}

/// True when `fastboot devices` lists the serial (i.e. the device is in bootloader/fastboot mode).
/// Check this before `run_fastboot`, otherwise fastboot waits for a device that never shows up.
pub async fn fastboot_has_device(serial: &str) -> Result<bool, PalError> {
    let clean_serial = validate_serial(serial)?;
    let out = exec("fastboot", &["devices"], FASTBOOT_TIMEOUT).await?;
    Ok(out
        .lines()
        .any(|line| line.split_whitespace().next() == Some(clean_serial)))
}

/// Verifies that the target Android device has accepted the RSA host key (`device` state).
pub async fn verify_adb_host_trust(serial: &str) -> Result<(), PalError> {
    let clean_serial = validate_serial(serial)?;
    let stdout = run_adb_command(&["devices"], ADB_DEVICES_TIMEOUT).await?;

    // No `.skip(1)`: the header and daemon-start lines never have the serial as first column.
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 && parts[0] == clean_serial {
            return match parts[1] {
                "device" => Ok(()),
                "unauthorized" => Err(PalError::UntrustedPeer(
                    "ADB RSA host key is unauthorized on device".to_string(),
                )),
                other => Err(PalError::UntrustedPeer(format!(
                    "Unexpected ADB device state: {other}"
                ))),
            };
        }
    }

    Err(PalError::Disconnected(clean_serial.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_a_phone_that_is_gone() {
        // Real stderr of adb 37.0.3 on Windows 11 after the phone dropped off USB (2026-12-04),
        // serial replaced.
        assert!(adb_reports_device_missing(
            "adb.exe: device '0a1b2c3d' not found",
            "0a1b2c3d"
        ));
        // Program name without ".exe" (adb on other systems; not verified) and a CRLF line end.
        assert!(adb_reports_device_missing(
            "adb: device '0a1b2c3d' not found\r\n",
            "0a1b2c3d"
        ));
    }

    #[test]
    fn other_failures_are_not_reported_as_disconnected() {
        // A different phone is missing: not this one.
        assert!(!adb_reports_device_missing(
            "adb.exe: device 'ffff0000' not found",
            "0a1b2c3d"
        ));
        // A command that failed on the phone itself.
        assert!(!adb_reports_device_missing(
            "/system/bin/sh: cat: /sys/x: Permission denied",
            "0a1b2c3d"
        ));
        assert!(!adb_reports_device_missing("", "0a1b2c3d"));
    }
}
