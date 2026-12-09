//! Hardened subprocess execution: no shell, hard timeout, child killed when the future is dropped.

use crate::core::pal::PalError;
use std::io::ErrorKind;
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;
use std::time::Duration;
use tokio::{process::Command, time::timeout};

/// Default upper bound for a single adb / libimobiledevice invocation.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// `CREATE_NO_WINDOW` process creation flag (Win32 `CreateProcess`). The release build is a GUI
/// app without a console, so every console tool it starts (adb, ...) would otherwise open its own
/// console window for a moment.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Captured result of a finished subprocess (stdout/stderr already trimmed).
#[derive(Debug, Clone)]
pub struct ExecOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Runs `program args...` (no shell) and returns its captured output, even for non-zero exit codes.
///
/// * `timeout`: a hung tool (e.g. `fastboot` waiting for a device) can no longer block forever.
/// * `kill_on_drop`: when the timeout drops the future, the child process is killed (no orphans).
/// * A program that cannot be found is reported as [`PalError::ToolNotFound`], so the UI can tell
///   the user to install it instead of showing a generic failure.
pub async fn exec_raw(
    program: &str,
    args: &[&str],
    limit: Duration,
) -> Result<ExecOutput, PalError> {
    let mut cmd = Command::new(program);
    cmd.args(args).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = timeout(limit, cmd.output())
        .await
        .map_err(|_| PalError::Transport(format!("{program} timed out after {limit:?}")))?
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => PalError::ToolNotFound(program.to_string()),
            _ => PalError::Transport(format!("Failed to execute {program}: {e}")),
        })?;

    Ok(ExecOutput {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).trim().to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
    })
}

/// Full path of Windows File Explorer: taken from the Windows folder, so a program with the same
/// name next to KOD or on PATH is never started instead (see SECURITY.md for the lookup order).
#[cfg(windows)]
fn explorer_path() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("explorer.exe")
}

/// Opens `dir` in File Explorer and returns at once. The folder is Explorer's only argument and
/// no shell is involved. Explorer hands the window to the running desktop and exits, often with
/// status 1, so its exit status is not checked and its end is not awaited (it must not be
/// killed either: when it is the desktop itself, that would close the window).
/// Must be called inside the async runtime (Tauri commands are).
#[cfg(windows)]
pub fn open_folder(dir: &Path) -> std::io::Result<()> {
    Command::new(explorer_path()).arg(dir).spawn().map(drop)
}

/// Only Windows is supported for now.
#[cfg(not(windows))]
pub fn open_folder(_dir: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        ErrorKind::Unsupported,
        "opening a folder is only supported on Windows",
    ))
}

/// Like [`exec_raw`] but maps a non-zero exit status to an error and returns stdout on success.
/// Raw stderr is logged at debug level only; it is never forwarded to the UI.
pub async fn exec(program: &str, args: &[&str], limit: Duration) -> Result<String, PalError> {
    let out = exec_raw(program, args, limit).await?;
    if !out.success {
        tracing::debug!(program, stderr = %out.stderr, "subprocess exited with failure");
        return Err(PalError::Transport(format!(
            "{program} exited with a non-zero status"
        )));
    }
    Ok(out.stdout)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn explorer_is_started_by_its_full_path() {
        let path = explorer_path();
        assert!(path.is_absolute());
        assert!(path.ends_with("explorer.exe"));
    }
}
