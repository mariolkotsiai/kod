import type { SlotStatus } from "../../types/toolkit";

interface SlotCardProps {
  slot: SlotStatus;
  selected: boolean;
  /** false = the phone in this slot is no longer listed as ready by adb; null = unknown. */
  reachable: boolean | null;
  disabled: boolean;
  onSelect: () => void;
  onDetach: () => void;
}

export function SlotCard({ slot, selected, reachable, disabled, onSelect, onDetach }: SlotCardProps) {
  const label = slot.slot === "Slot0" ? "Slot 1" : "Slot 2";
  return (
    <div
      className={`rounded-lg border p-4 transition ${
        selected
          ? "border-cyan-400 bg-slate-800/90"
          : "border-slate-700 bg-slate-900/70 hover:border-slate-500"
      }`}
    >
      <button type="button" onClick={onSelect} className="w-full text-left">
        <div className="flex items-center justify-between">
          <span className="font-mono text-sm font-semibold text-cyan-300">{label}</span>
          <span
            className={`rounded px-2 py-0.5 text-xs font-medium ${
              slot.occupied ? "bg-emerald-950 text-emerald-300" : "bg-slate-800 text-slate-400"
            }`}
          >
            {slot.occupied ? slot.platform ?? "ACTIVE" : "EMPTY"}
          </span>
        </div>
        {slot.occupied ? (
          <>
            <p className="mt-2 truncate text-sm text-slate-100">
              {slot.display_name ?? "Connected phone"}
            </p>
            <p className="truncate font-mono text-xs text-slate-400">{slot.device_id}</p>
          </>
        ) : (
          <p className="mt-2 text-xs text-slate-400">No phone. Connect one below.</p>
        )}
      </button>
      {slot.occupied && reachable === false && (
        <p className="mt-2 text-xs text-amber-300">
          Not responding: check the cable and that the phone is unlocked, or try another USB port.
        </p>
      )}
      {slot.occupied && (
        <button
          type="button"
          disabled={disabled}
          onClick={onDetach}
          className="mt-3 rounded border border-slate-600 px-3 py-1 text-xs hover:border-slate-400 disabled:opacity-40"
        >
          Remove from slot
        </button>
      )}
    </div>
  );
}
