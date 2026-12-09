import { useState } from "react";
import { BackupPanel } from "./components/BackupRestore/BackupPanel";
import { ConnectPanel } from "./components/DeviceManager/ConnectPanel";
import { SlotCard } from "./components/DeviceManager/SlotCard";
import {
  DiagnosticsPanel,
  type DiagnosticsMeasurement,
} from "./components/Diagnostics/DiagnosticsPanel";
import { ZeroTrustBanner } from "./components/SecurityStatus/ZeroTrustBanner";
import { useDevicePool } from "./hooks/useDevicePool";
import type { AndroidScan, SlotStatus } from "./types/toolkit";

/** Whether the phone in a slot is still listed as ready by adb (null = cannot tell). */
function isReachable(slot: SlotStatus, scan: AndroidScan | null): boolean | null {
  if (!slot.occupied || slot.platform !== "Android" || !scan?.adb) return null;
  return scan.devices.some((d) => d.serial === slot.device_id && d.state === "Device");
}

export default function App() {
  const {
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
    backupsLocation,
    openBackupsFolder,
  } = useDevicePool();
  const [selected, setSelected] = useState<0 | 1>(0);
  const [measurement, setMeasurement] = useState<DiagnosticsMeasurement | null>(null);

  const current: SlotStatus | undefined = slots[selected];
  const hasDevice = current?.occupied ?? false;
  // Only the report of the phone that is in the selected slot right now. A report that arrives
  // after the user picked the other slot is not shown under the wrong phone.
  const shownMeasurement =
    measurement &&
    current?.occupied &&
    measurement.report.slot === current.slot &&
    measurement.report.device_id === current.device_id
      ? measurement
      : null;
  const stale = current ? isReachable(current, scan) === false : false;

  const handleRunDiagnostics = async () => {
    const report = await runDiagnostics(selected);
    // On failure the last measurement stays, with its time; the banner shows the error.
    if (report) {
      setMeasurement({ report, measuredAt: new Date() });
    }
  };

  const handleAttach = async (serial: string, slotIdx: 0 | 1) => {
    if (await attachAndroid(serial, slotIdx)) {
      setSelected(slotIdx);
      setMeasurement(null);
    }
  };

  const handleDetach = async (slotIdx: 0 | 1) => {
    if ((await detachSlot(slotIdx)) && slotIdx === selected) {
      setMeasurement(null);
    }
  };

  return (
    <main className="min-h-screen bg-slate-950 p-6 text-slate-100">
      <div className="mx-auto max-w-4xl space-y-4">
        <header className="flex items-center justify-between">
          <h1 className="text-lg font-semibold">Kernel Overview &amp; Diagnostics - KOD</h1>
          <button
            type="button"
            onClick={() => {
              void refreshSlots();
              void scanAndroid();
            }}
            className="rounded border border-slate-700 px-3 py-1.5 text-xs hover:border-slate-500"
          >
            Refresh
          </button>
        </header>

        <ZeroTrustBanner error={error} />

        <div className="grid gap-3 sm:grid-cols-2">
          {slots.map((slot, idx) => {
            const slotIdx = idx === 0 ? 0 : 1;
            return (
              <SlotCard
                key={slot.slot}
                slot={slot}
                selected={selected === slotIdx}
                reachable={isReachable(slot, scan)}
                disabled={busy}
                onSelect={() => {
                  setSelected(slotIdx);
                  setMeasurement(null);
                }}
                onDetach={() => void handleDetach(slotIdx)}
              />
            );
          })}
        </div>

        <ConnectPanel
          scan={scan}
          scanError={scanError}
          slots={slots}
          disabled={busy}
          onAttach={(serial, slotIdx) => void handleAttach(serial, slotIdx)}
        />

        <DiagnosticsPanel
          measurement={shownMeasurement}
          stale={stale}
          disabled={busy || !hasDevice}
          onRun={() => void handleRunDiagnostics()}
        />
        <BackupPanel
          disabled={busy || !hasDevice}
          location={backupsLocation}
          onBackup={(mode, passphrase) => runBackup(selected, mode, passphrase)}
          onOpenFolder={() => void openBackupsFolder()}
        />
      </div>
    </main>
  );
}
