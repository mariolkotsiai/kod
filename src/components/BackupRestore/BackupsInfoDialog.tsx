import { useEffect, useRef } from "react";

interface BackupsInfoDialogProps {
  open: boolean;
  /** Full path of the backups folder; null while unknown. */
  location: string | null;
  onClose: () => void;
  onOpenFolder: () => void;
}

/** Small pop-up: where backups are saved, how to find them, and how they can be lost. */
export function BackupsInfoDialog({ open, location, onClose, onOpenFolder }: BackupsInfoDialogProps) {
  const ref = useRef<HTMLDialogElement>(null);

  // The native <dialog> gives a modal window, Esc to close and focus handling for free.
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);

  // Esc closes the dialog without React noticing: report every close back to the parent.
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    dialog.addEventListener("close", onClose);
    return () => dialog.removeEventListener("close", onClose);
  }, [onClose]);

  return (
    <dialog
      ref={ref}
      aria-labelledby="backups-info-title"
      className="w-full max-w-lg rounded-lg border border-slate-700 bg-slate-900 p-5 text-slate-100 backdrop:bg-black/60"
    >
      <h3 id="backups-info-title" className="text-sm font-semibold text-cyan-300">
        Where are my backups?
      </h3>
      <p className="mt-3 text-xs text-slate-300">
        KOD saves every backup as an encrypted <span className="font-mono">.ombackup</span> file in
        this folder:
      </p>
      <p className="mt-2 select-all break-all rounded border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100">
        {location ?? "Unknown"}
      </p>
      <ul className="mt-3 list-disc space-y-1.5 pl-5 text-xs text-slate-300">
        <li>
          To find it: click <strong>Open folder</strong>, or press <strong>Win + R</strong>, paste
          the path above and press Enter. One click on the path selects all of it.
        </li>
        <li>Keep a copy somewhere else too, for example on another disk or a USB stick.</li>
        <li className="text-amber-300">
          Uninstalling KOD with &quot;Delete the application data&quot; ticked deletes this folder
          and every backup in it.
        </li>
        <li>A backup opens only with the passphrase it was made with.</li>
      </ul>
      <div className="mt-4 flex justify-end gap-2">
        <button
          type="button"
          onClick={onOpenFolder}
          className="rounded border border-slate-600 px-3 py-1.5 text-xs hover:border-slate-400"
        >
          Open folder
        </button>
        <button
          type="button"
          autoFocus
          onClick={onClose}
          className="rounded bg-cyan-500 px-3 py-1.5 text-xs font-semibold text-slate-950"
        >
          Close
        </button>
      </div>
    </dialog>
  );
}
