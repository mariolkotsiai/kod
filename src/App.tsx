import { useState } from "react";
import { BackupPanel } from "./components/BackupRestore/BackupPanel";
import { ConnectPanel } from "./components/DeviceManager/ConnectPanel";
import { SlotCard } from "./components/DeviceManager/SlotCard";
import { DiagnosticsPanel } from "./components/Diagnostics/DiagnosticsPanel";
import { ZeroTrustBanner } from "./components/SecurityStatus/ZeroTrustBanner";
import { useDevicePool } from "./hooks/useDevicePool";
import type { AndroidScan, DiagnosticsReport, SlotStatus } from "./types/toolkit";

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
  } = useDevicePool();
  const [selected, setSelected] = useState<0 | 1>(0);
  const [report, setReport] = useState<DiagnosticsReport | null>(null);

  const hasDevice = slots[selected]?.occupied ?? false;

  const handleRunDiagnostics = async () => {
    setReport(await runDiagnostics(selected));
  };

  const handleAttach = async (serial: string, slotIdx: 0 | 1) => {
    if (await attachAndroid(serial, slotIdx)) {
      setSelected(slotIdx);
      setReport(null);
    }
  };

  const handleDetach = async (slotIdx: 0 | 1) => {
    if ((await detachSlot(slotIdx)) && slotIdx === selected) {
      setReport(null);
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
                  setReport(null);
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
          report={report}
          disabled={busy || !hasDevice}
          onRun={() => void handleRunDiagnostics()}
        />
        <BackupPanel
          disabled={busy || !hasDevice}
          onBackup={(mode, passphrase) => runBackup(selected, mode, passphrase)}
        />
      </div>
    </main>
  );
}
