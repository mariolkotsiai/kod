import type { AdbState, AndroidCandidate, AndroidScan, SlotStatus } from "../../types/toolkit";

const PLATFORM_TOOLS_URL = "https://developer.android.com/tools/releases/platform-tools";

/** Short label and, when the phone cannot be used yet, what the user has to do. */
const STATE_INFO: Record<AdbState, { label: string; hint: string | null; ready: boolean }> = {
  Device: { label: "Ready", hint: null, ready: true },
  Unauthorized: {
    label: "Waiting for approval",
    hint: 'Unlock the phone and accept "Allow USB debugging?" for this computer.',
    ready: false,
  },
  Offline: {
    label: "Not responding",
    hint: "Unplug the cable and connect it again.",
    ready: false,
  },
  NoPermissions: {
    label: "No access",
    hint: "This computer does not allow access to the phone's USB device.",
    ready: false,
  },
  NotBootedNormally: {
    label: "Recovery / bootloader",
    hint: "Start the phone normally.",
    ready: false,
  },
  Unknown: {
    label: "Unknown state",
    hint: "KOD does not support this state.",
    ready: false,
  },
};

interface ConnectPanelProps {
  scan: AndroidScan | null;
  scanError: string | null;
  slots: SlotStatus[];
  disabled: boolean;
  onAttach: (serial: string, slotIdx: 0 | 1) => void;
}

function AdbMissing() {
  return (
    <div className="mt-3 space-y-1 rounded border border-amber-700 bg-amber-950/40 p-3 text-xs text-amber-100">
      <p className="font-semibold">adb (Android SDK Platform-Tools) was not found.</p>
      <p>
        Download Platform-Tools from Google, extract the zip to a folder, add that folder to your{" "}
        <span className="font-mono">PATH</span>, then start KOD again. KOD cannot include adb
        because of Google's license terms.
      </p>
      {/* Plain text, not a link: the app window must never navigate away to a website. */}
      <p className="select-all break-all font-mono text-amber-200">{PLATFORM_TOOLS_URL}</p>
    </div>
  );
}

function CandidateRow({
  device,
  freeSlots,
  disabled,
  onAttach,
}: {
  device: AndroidCandidate;
  freeSlots: (0 | 1)[];
  disabled: boolean;
  onAttach: (serial: string, slotIdx: 0 | 1) => void;
}) {
  const info = STATE_INFO[device.state];
  const attachedTo =
    device.attached_slot === null ? null : device.attached_slot === "Slot0" ? 1 : 2;

  return (
    <li className="rounded border border-slate-800 bg-slate-950/70 p-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm text-slate-100">{device.model ?? "Android phone"}</span>
        <span className="font-mono text-xs text-slate-400">{device.serial}</span>
        <span
          className={`rounded px-2 py-0.5 text-xs font-medium ${
            info.ready ? "bg-emerald-950 text-emerald-300" : "bg-amber-950 text-amber-300"
          }`}
        >
          {info.label}
        </span>
        <div className="ml-auto flex gap-2">
          {attachedTo !== null ? (
            <span className="text-xs text-cyan-300">In slot {attachedTo}</span>
          ) : (
            info.ready &&
            freeSlots.map((idx) => (
              <button
                key={idx}
                type="button"
                disabled={disabled}
                onClick={() => onAttach(device.serial, idx)}
                className="rounded bg-cyan-500 px-3 py-1 text-xs font-semibold text-slate-950 disabled:opacity-40"
              >
                Use in slot {idx + 1}
              </button>
            ))
          )}
          {attachedTo === null && info.ready && freeSlots.length === 0 && (
            <span className="text-xs text-slate-400">Both slots are in use</span>
          )}
        </div>
      </div>
      {info.hint && <p className="mt-2 text-xs text-amber-200">{info.hint}</p>}
    </li>
  );
}

export function ConnectPanel({ scan, scanError, slots, disabled, onAttach }: ConnectPanelProps) {
  const freeSlots = slots
    .map((s, idx) => (s.occupied ? null : idx === 0 ? 0 : 1))
    .filter((idx): idx is 0 | 1 => idx !== null);

  return (
    <div className="rounded-lg border border-slate-700 bg-slate-900/80 p-4 text-slate-100">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-sm font-semibold uppercase tracking-wider text-cyan-300">
          Connect a phone
        </h2>
        {scan?.adb && (
          // Shows which adb runs, so a wrong or unexpected copy is visible (see SECURITY.md).
          <span className="break-all font-mono text-xs text-slate-500">
            adb {scan.adb.version ?? "(version unknown)"}
            {scan.adb.path ? ` · ${scan.adb.path}` : ""}
          </span>
        )}
      </div>

      {scan === null && !scanError && (
        <p className="mt-3 text-xs text-slate-400">Looking for phones...</p>
      )}
      {scanError && <p className="mt-3 text-xs text-rose-300">Could not list phones: {scanError}</p>}
      {scan !== null && scan.adb === null && <AdbMissing />}

      {scan?.adb && scan.devices.length === 0 && (
        <p className="mt-3 text-xs text-slate-400">
          No Android phone found. Connect the cable, unlock the phone and make sure USB debugging is
          on (Settings &gt; Developer options).
        </p>
      )}
      {scan?.adb && scan.devices.length > 0 && (
        <ul className="mt-3 space-y-2">
          {scan.devices.map((d) => (
            <CandidateRow
              key={d.serial}
              device={d}
              freeSlots={freeSlots}
              disabled={disabled}
              onAttach={onAttach}
            />
          ))}
        </ul>
      )}

      <p className="mt-3 text-xs text-slate-500">
        iPhone: not available on Windows yet (the libimobiledevice tools are not included).
      </p>
    </div>
  );
}
