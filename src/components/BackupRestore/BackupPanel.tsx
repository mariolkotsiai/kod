import { useCallback, useState } from "react";
import type { BackupMode, BackupResult } from "../../types/toolkit";
import { BackupsInfoDialog } from "./BackupsInfoDialog";

const MIN_PASSPHRASE_CHARS = 12;

/** Modes the backend implements today; the others are listed but disabled. */
const MODES: { value: BackupMode; label: string; available: boolean }[] = [
  { value: "Selective", label: "Selective (contacts)", available: true },
  { value: "FullData", label: "FullData (not implemented)", available: false },
  { value: "FullImage", label: "FullImage (not implemented)", available: false },
];

interface BackupPanelProps {
  disabled: boolean;
  /** Full path of the backups folder; null while unknown. */
  location: string | null;
  onBackup: (mode: BackupMode, passphrase: string) => Promise<BackupResult | null>;
  onOpenFolder: () => void;
}

export function BackupPanel({ disabled, location, onBackup, onOpenFolder }: BackupPanelProps) {
  const [mode, setMode] = useState<BackupMode>("Selective");
  const [passphrase, setPassphrase] = useState("");
  const [confirm, setConfirm] = useState("");
  const [lastBackup, setLastBackup] = useState<BackupResult | null>(null);
  const [infoOpen, setInfoOpen] = useState(false);
  const closeInfo = useCallback(() => setInfoOpen(false), []);

  // Count code points like the backend (chars().count()), not UTF-16 units.
  const chars = [...passphrase].length;
  const longEnough = chars >= MIN_PASSPHRASE_CHARS;
  const matches = passphrase === confirm;
  const canSubmit = !disabled && longEnough && matches;

  const handleTrigger = async () => {
    if (!canSubmit) return;
    try {
      const result = await onBackup(mode, passphrase);
      if (result) setLastBackup(result);
    } finally {
      // Never keep the secret in component state, whether the backup succeeded or failed.
      setPassphrase("");
      setConfirm("");
    }
  };

  const inputClass =
    "flex-1 rounded border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100";

  return (
    <div className="rounded-lg border border-slate-700 bg-slate-900/80 p-4 text-slate-100">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold uppercase tracking-wider text-cyan-300">
          Encrypted Backup (Argon2id + AES-256-GCM)
        </h2>
        <button
          type="button"
          onClick={() => setInfoOpen(true)}
          className="shrink-0 text-xs text-cyan-300 underline-offset-2 hover:underline"
        >
          Where are my backups?
        </button>
      </div>
      <div className="mt-3 flex flex-col gap-2 sm:flex-row">
        <select
          value={mode}
          onChange={(e) => setMode(e.target.value as BackupMode)}
          className="rounded border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100"
        >
          {MODES.map((m) => (
            <option key={m.value} value={m.value} disabled={!m.available}>
              {m.label}
            </option>
          ))}
        </select>
        <input
          type="password"
          autoComplete="new-password"
          placeholder={`Passphrase (min ${MIN_PASSPHRASE_CHARS} chars)`}
          value={passphrase}
          onChange={(e) => setPassphrase(e.target.value)}
          className={inputClass}
        />
        <input
          type="password"
          autoComplete="new-password"
          placeholder="Confirm passphrase"
          value={confirm}
          onChange={(e) => setConfirm(e.target.value)}
          className={inputClass}
        />
        <button
          type="button"
          disabled={!canSubmit}
          onClick={handleTrigger}
          className="rounded bg-emerald-500 px-4 py-2 text-xs font-semibold text-slate-950 disabled:opacity-40"
        >
          Create Backup
        </button>
      </div>
      {chars > 0 && (
        <p className={`mt-2 text-xs ${longEnough ? "text-emerald-300" : "text-amber-300"}`}>
          {chars}/{MIN_PASSPHRASE_CHARS} characters
          {longEnough ? "" : ` (${MIN_PASSPHRASE_CHARS - chars} more needed)`}
        </p>
      )}
      {confirm.length > 0 && !matches && (
        <p className="mt-2 text-xs text-rose-300">Passphrases do not match.</p>
      )}
      <p className="mt-2 text-xs text-slate-400">
        Use at least {MIN_PASSPHRASE_CHARS} characters: a few unrelated words are strong and easy to
        remember. A lost passphrase cannot be recovered: the backup cannot be decrypted without it.
      </p>
      {lastBackup && (
        <div className="mt-3 space-y-1 text-xs text-emerald-300">
          {lastBackup.item_count !== null && (
            <p>
              Saved {lastBackup.item_count} contact phone number
              {lastBackup.item_count === 1 ? "" : "s"}.
            </p>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <span>Saved to:</span>
            <span className="select-all break-all font-mono text-slate-100">
              {lastBackup.archive_path}
            </span>
            <button
              type="button"
              onClick={onOpenFolder}
              className="rounded border border-slate-600 px-2 py-0.5 text-slate-100 hover:border-slate-400"
            >
              Open folder
            </button>
          </div>
          <p className="break-all font-mono">
            SHA-256: {lastBackup.sha256_hex} ({lastBackup.size_bytes} B)
          </p>
        </div>
      )}
      <BackupsInfoDialog
        open={infoOpen}
        location={location}
        onClose={closeInfo}
        onOpenFolder={onOpenFolder}
      />
    </div>
  );
}
