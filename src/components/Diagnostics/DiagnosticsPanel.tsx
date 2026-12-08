import type { DiagnosticsReport } from "../../types/toolkit";
import { formatBytes, formatTime } from "../../utils/format";

/** A diagnostics report and when KOD received it. */
export interface DiagnosticsMeasurement {
  report: DiagnosticsReport;
  measuredAt: Date;
}

interface DiagnosticsPanelProps {
  measurement: DiagnosticsMeasurement | null;
  /** true = the phone stopped responding after this measurement, so the values may be out of date. */
  stale: boolean;
  onRun: () => void;
  disabled: boolean;
}

/** null means "not measured": show that explicitly instead of a default value. */
function orNA(value: number | null, suffix = ""): string {
  return value === null ? "n/a" : `${value}${suffix}`;
}

export function DiagnosticsPanel({ measurement, stale, onRun, disabled }: DiagnosticsPanelProps) {
  const report = measurement?.report ?? null;
  const time = measurement ? formatTime(measurement.measuredAt) : "";
  return (
    <div className="rounded-lg border border-slate-700 bg-slate-900/80 p-4 text-slate-100">
      <div className="flex items-center justify-between">
        <h2 className="text-sm font-semibold uppercase tracking-wider text-cyan-300">
          Hardware & Digitizer Diagnostics
        </h2>
        <button
          type="button"
          disabled={disabled}
          onClick={onRun}
          className="rounded bg-cyan-500 px-3 py-1.5 text-xs font-semibold text-slate-950 disabled:opacity-40"
        >
          Run Diagnostics
        </button>
      </div>

      {report ? (
        <>
          {stale ? (
            <p className="mt-3 rounded border border-amber-700/60 bg-amber-950/40 p-2 text-xs text-amber-300">
              Last measurement, at {time}. The phone is not responding now, so these values may be
              out of date.
            </p>
          ) : (
            <p className="mt-2 text-xs text-slate-400">Measured at {time}</p>
          )}
          {/* Dimmed while stale, so old values do not look like live readings. */}
          <div
            className={`mt-3 grid grid-cols-1 gap-3 text-xs sm:grid-cols-3 ${stale ? "opacity-50" : ""}`}
          >
            <div className="rounded border border-slate-800 bg-slate-950/70 p-3">
              <div className="text-slate-400">Battery</div>
              <div className="mt-1 space-y-0.5 font-mono text-sm text-emerald-300">
                <div>Level: {orNA(report.battery.level_percent, "%")}</div>
                <div>Health: {orNA(report.battery.health_percent, "%")}</div>
                <div>Cycles: {orNA(report.battery.cycle_count)}</div>
                <div>Capacity: {orNA(report.battery.full_charge_capacity_mah, " mAh")}</div>
                <div>Temp: {orNA(report.battery.temperature_celsius, "°C")}</div>
              </div>
            </div>
            <div className="rounded border border-slate-800 bg-slate-950/70 p-3">
              <div className="text-slate-400">Storage</div>
              <div className="mt-1 font-mono text-sm text-slate-200">
                {report.storage
                  ? `${formatBytes(report.storage.used_bytes)} / ${formatBytes(report.storage.total_bytes)}`
                  : "Not measured"}
              </div>
            </div>
            <div className="rounded border border-slate-800 bg-slate-950/70 p-3">
              <div className="text-slate-400">Digitizer Matrix</div>
              <div className="mt-1 font-mono text-sm text-cyan-200">
                {report.digitizer
                  ? `${report.digitizer.rows}x${report.digitizer.cols} | ${
                      report.digitizer.passed ? "PASS" : "FAIL"
                    }`
                  : "Not measured"}
              </div>
            </div>
          </div>
        </>
      ) : (
        <p className="mt-3 text-xs text-slate-400">No diagnostics report collected for active slot.</p>
      )}
    </div>
  );
}
