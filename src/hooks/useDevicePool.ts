import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type {
  AndroidScan,
  BackupMode,
  BackupResult,
  DiagnosticsReport,
  RestoreMode,
  RestoreResult,
  SlotStatus,
} from "../types/toolkit";

/** How often the app asks adb which phones are connected. */
const SCAN_INTERVAL_MS = 3000;

/** The backend rejects with a plain string; fall back gracefully for any other shape. */
function toMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  try {
    return JSON.stringify(err);
  } catch {
    return "Unknown error";
  }
}

export function useDevicePool() {
  const [slots, setSlots] = useState<SlotStatus[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [scan, setScan] = useState<AndroidScan | null>(null);
  /** Kept apart from `error`, so the background scan never hides the result of a user action. */
  const [scanError, setScanError] = useState<string | null>(null);
  /** True while a scan is running: a slow adb must not pile up overlapping scans. */
  const scanning = useRef(false);

  const refreshSlots = useCallback(async () => {
    try {
      const data = await invoke<SlotStatus[]>("get_slots");
      setSlots(data);
      setError(null);
    } catch (err) {
      setError(toMessage(err));
    }
  }, []);

  const scanAndroid = useCallback(async () => {
    if (scanning.current) return;
    scanning.current = true;
    try {
      setScan(await invoke<AndroidScan>("scan_android"));
      setScanError(null);
    } catch (err) {
      setScanError(toMessage(err));
    } finally {
      scanning.current = false;
    }
  }, []);

  useEffect(() => {
    void refreshSlots();
  }, [refreshSlots]);

  // Scan now, then every few seconds while the window is visible.
  useEffect(() => {
    void scanAndroid();
    const timer = window.setInterval(() => {
      if (!document.hidden) void scanAndroid();
    }, SCAN_INTERVAL_MS);
    return () => window.clearInterval(timer);
  }, [scanAndroid]);

  /** Puts an authorized Android phone into a slot. Returns true on success. */
  const attachAndroid = useCallback(
    async (serial: string, slotIdx: 0 | 1): Promise<boolean> => {
      setBusy(true);
      try {
        setSlots(await invoke<SlotStatus[]>("attach_android", { serial, slotIdx }));
        setError(null);
        return true;
      } catch (err) {
        setError(toMessage(err));
        return false;
      } finally {
        setBusy(false);
        void scanAndroid();
      }
    },
    [scanAndroid]
  );

  /** Frees a slot. The phone itself is not changed. */
  const detachSlot = useCallback(
    async (slotIdx: 0 | 1): Promise<boolean> => {
      setBusy(true);
      try {
        setSlots(await invoke<SlotStatus[]>("detach_slot", { slotIdx }));
        setError(null);
        return true;
      } catch (err) {
        setError(toMessage(err));
        return false;
      } finally {
        setBusy(false);
        void scanAndroid();
      }
    },
    [scanAndroid]
  );

  const runDiagnostics = useCallback(async (slotIdx: 0 | 1): Promise<DiagnosticsReport | null> => {
    setBusy(true);
    try {
      const report = await invoke<DiagnosticsReport>("run_diagnostics", { slotIdx });
      setError(null);
      return report;
    } catch (err) {
      setError(toMessage(err));
      return null;
    } finally {
      setBusy(false);
    }
  }, []);

  const runBackup = useCallback(
    async (slotIdx: 0 | 1, mode: BackupMode, passphrase: string): Promise<BackupResult | null> => {
      setBusy(true);
      try {
        const res = await invoke<BackupResult>("run_backup", { slotIdx, mode, passphrase });
        setError(null);
        return res;
      } catch (err) {
        setError(toMessage(err));
        return null;
      } finally {
        setBusy(false);
      }
    },
    []
  );

  /** Where backups are saved (null until the backend answered). */
  const [backupsLocation, setBackupsLocation] = useState<string | null>(null);

  useEffect(() => {
    invoke<string>("backups_location")
      .then(setBackupsLocation)
      .catch((err: unknown) => setError(toMessage(err)));
  }, []);

  const openBackupsFolder = useCallback(async () => {
    try {
      await invoke("open_backups_folder");
    } catch (err) {
      setError(toMessage(err));
    }
  }, []);

  const runRestore = useCallback(
    async (
      slotIdx: 0 | 1,
      backupPath: string,
      mode: RestoreMode,
      passphrase: string,
      expectedSha256?: string
    ): Promise<RestoreResult | null> => {
      setBusy(true);
      try {
        const res = await invoke<RestoreResult>("run_restore", {
          slotIdx,
          backupPath,
          mode,
          passphrase,
          expectedSha256: expectedSha256 ?? null,
        });
        setError(null);
        return res;
      } catch (err) {
        setError(toMessage(err));
        return null;
      } finally {
        setBusy(false);
      }
    },
    []
  );

  return {
    slots,
    error,
    busy,
    scan,
    scanError,
    refreshSlots,
    scanAndroid,
    attachAndroid,
    detachSlot,
    runDiagnostics,
    runBackup,
    runRestore,
    backupsLocation,
    openBackupsFolder,
  };
}
