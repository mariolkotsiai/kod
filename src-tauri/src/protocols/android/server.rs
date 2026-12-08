//! Stopping the adb server when KOD closes, but only when KOD started it.
//!
//! The first `adb` command on a computer starts the adb server: a background `adb` process that
//! talks to the phones over USB and listens on 127.0.0.1:5037. It keeps running after that command
//! ends, and after KOD ends. Other tools (Android Studio, scrcpy, ...) share the same server, so KOD
//! stops it on exit only when one of KOD's own adb commands started it.
//!
//! When KOD is killed (Task Manager, crash) no exit code runs, so a server it started keeps running.

use crate::core::exec::exec_raw;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Line that adb prints on stderr after it started the server. Source: AOSP
/// packages/modules/adb, client/adb_client.cpp, `__adb_check_server_version()`, main branch
/// (read 2026-12-08): `fprintf(stderr, "* daemon started successfully\n");`
const SERVER_STARTED_LINE: &str = "* daemon started successfully";
/// `adb kill-server` only asks the local server to stop, so it should finish at once.
const KILL_SERVER_TIMEOUT: Duration = Duration::from_secs(5);

/// Remembers whether one of KOD's adb commands started the adb server.
struct ServerOwnership {
    started_by_kod: AtomicBool,
}

impl ServerOwnership {
    const fn new() -> Self {
        Self {
            started_by_kod: AtomicBool::new(false),
        }
    }

    /// Looks at the stderr of a finished adb command.
    fn note(&self, stderr: &str) {
        if reports_server_start(stderr) {
            self.started_by_kod.store(true, Ordering::SeqCst);
        }
    }

    /// True the first time it is called after KOD started the server, false after that, so the
    /// server is stopped at most once.
    fn take(&self) -> bool {
        self.started_by_kod.swap(false, Ordering::SeqCst)
    }
}

/// One per process: the adb server is shared by the whole computer.
static OWNERSHIP: ServerOwnership = ServerOwnership::new();

/// True when adb's stderr says that this command started the adb server.
fn reports_server_start(stderr: &str) -> bool {
    stderr
        .lines()
        .any(|line| line.trim() == SERVER_STARTED_LINE)
}

/// Called with the stderr of every adb command KOD runs (see `executor::exec_adb`).
pub(crate) fn note_adb_stderr(stderr: &str) {
    OWNERSHIP.note(stderr);
}

/// Stops the adb server if KOD started it, and leaves a server that another tool started alone.
/// Called once, when the app exits. Errors are only logged: KOD is closing anyway.
pub async fn stop_if_started_by_kod() {
    if !OWNERSHIP.take() {
        return;
    }
    match exec_raw("adb", &["kill-server"], KILL_SERVER_TIMEOUT).await {
        Ok(out) if out.success => tracing::info!("stopped the adb server that KOD started"),
        Ok(out) => tracing::warn!(stderr = %out.stderr, "adb kill-server failed"),
        Err(e) => tracing::warn!(error = %e, "could not run adb kill-server"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_that_adb_started_the_server() {
        // Real output of adb 37.0.3 on Windows 11 when no server was running (2026-12-08; line
        // ends not captured, Windows ones used here). It matches the AOSP format strings.
        let started = "* daemon not running; starting now at tcp:5037\r\n\
                       * daemon started successfully\r\n";
        assert!(reports_server_start(started));
        // After a version mismatch adb stops the old server and starts its own.
        let restarted = "adb server version (40) doesn't match this client (41); killing...\n\
                         * daemon started successfully\n";
        assert!(reports_server_start(restarted));
    }

    #[test]
    fn other_output_does_not_count_as_a_start() {
        // A server was already running: adb prints nothing about it.
        assert!(!reports_server_start(""));
        // The start failed: no server of KOD's is running.
        assert!(!reports_server_start(
            "* daemon not running; starting now at tcp:5037\n* failed to start daemon\n"
        ));
        assert!(!reports_server_start(
            "adb.exe: device '0a1b2c3d' not found"
        ));
        // Only the whole line counts, not the words somewhere inside another message.
        assert!(!reports_server_start(
            "error: * daemon started successfully was expected"
        ));
    }

    #[test]
    fn the_server_is_stopped_only_if_kod_started_it_and_only_once() {
        let ownership = ServerOwnership::new();
        // Commands that found a running server: KOD does not own it.
        ownership.note("");
        ownership.note("adb.exe: device '0a1b2c3d' not found");
        assert!(!ownership.take());

        // One command started it; later commands print nothing about the server.
        ownership.note(
            "* daemon not running; starting now at tcp:5037\n* daemon started successfully\n",
        );
        ownership.note("");
        assert!(ownership.take());
        // Already handled: a second exit event does not run `adb kill-server` again.
        assert!(!ownership.take());
    }
}
