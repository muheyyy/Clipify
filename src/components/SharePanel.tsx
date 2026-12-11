import { useEffect, useState } from "react";
import { api, CHANNELS, listen } from "../lib/bridge";
import { formatBytes, formatTimecode } from "../lib/format";
import { dragOut } from "../lib/mixer";
import type { ClipMetadata, TrimResult } from "../lib/types";
import { Icon, Seg } from "./ui";

const SIZES: { value: number; label: string }[] = [
  { value: 0, label: "Original" },
  { value: 10, label: "10 MB" },
  { value: 50, label: "50 MB" },
  { value: 100, label: "100 MB" },
];
const KEY = "clipify.shareSize";
const exportName = (clip: ClipMetadata) => {
  const date = new Date(clip.created_unix_ms);
  const day = String(date.getDate()).padStart(2, "0");
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const game = clip.game ? clip.game.replace(/\.exe$/i, "").replace(/[-_]/g, " ").replace(/\b\w/g, (letter) => letter.toUpperCase()) : "Desktop";
  return `${game} ${day}-${month}`;
};

/**
 * Export & share: pick a target file size (Discord-style presets), export
 * the current selection with the editor's track mix, then drag the result
 * straight into Discord, Explorer or a browser upload.
 */
export function SharePanel({
  clip,
  range,
  gains,
  onClose,
  notify,
}: {
  clip: ClipMetadata;
  range: [number, number];
  gains: () => number[];
  onClose: () => void;
  notify: (msg: string, error?: boolean) => void;
}) {
  const [size, setSize] = useState<number>(() => Number(localStorage.getItem(KEY) ?? 50) || 0);
  const [fileName, setFileName] = useState(() => exportName(clip));
  const [progress, setProgress] = useState<number | null>(null);
  const [result, setResult] = useState<TrimResult | null>(null);
  const selection = range[1] - range[0];
  // Rough source size of the selection, to tell when "Original" already fits.
  const estimate = clip.duration_seconds > 0 ? (clip.size_bytes * selection) / clip.duration_seconds : 0;

  useEffect(() => {
    const un = listen<number>(CHANNELS.exportProgress, (p) => setProgress((cur) => (cur === null ? cur : p)));
    return () => void un.then((f) => f());
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && progress === null && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [progress, onClose]);

  const run = async () => {
    localStorage.setItem(KEY, String(size));
    setResult(null);
    setProgress(0);
    try {
      const r = await api.exportClip(clip.path, range[0], range[1], gains(), size || null, fileName);
      setResult(r);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setProgress(null);
    }
  };

  return (
    <div className="share-backdrop" onMouseDown={(e) => e.target === e.currentTarget && progress === null && onClose()}>
      <div className="share">
        <div className="share-head">
          {result ? (
            <button className="btn icon ghost" title="Andere Größe" onClick={() => setResult(null)}>
              <Icon name="chevL" />
            </button>
          ) : (
            <span style={{ width: 32 }} />
          )}
          <b>Exportieren &amp; teilen</b>
          <button className="btn icon ghost" title="Schließen" disabled={progress !== null} onClick={onClose}>
            <Icon name="x" />
          </button>
        </div>

        {!result ? (
          <>
            <label className="share-label" htmlFor="export-file-name">Dateiname</label>
            <input id="export-file-name" className="input" value={fileName} maxLength={100} onChange={(e) => setFileName(e.target.value)} placeholder="Clip" />
            <div className="share-label">Dateigröße wählen</div>
            <Seg value={size} options={SIZES} onChange={setSize} />
            <p className="hint share-hint">
              {size === 0
                ? "Volle Qualität, Video wird nicht neu kodiert."
                : estimate > 0 && estimate < size * 1024 * 1024 * 0.9
                  ? `Passt schon in ${size} MB – volle Qualität.`
                  : `Wird auf unter ${size} MB verkleinert (Auflösung/Bitrate passen sich an).`}
              {" · "}Auswahl {formatTimecode(selection)}
            </p>
            <button className="btn primary share-go" disabled={progress !== null} onClick={() => void run()}>
              {progress === null ? (
                <>
                  <Icon name="download" /> Exportieren
                </>
              ) : (
                `Exportiere … ${Math.round(progress * 100)} %`
              )}
            </button>
            {progress !== null && (
              <div className="share-progress">
                <div style={{ width: `${Math.round(progress * 100)}%` }} />
              </div>
            )}
          </>
        ) : (
          <>
            <div className="share-flow">
              <Icon name="record" size={20} />
              <span className="share-dots" />
              <Icon name="copy" size={20} />
              <span className="share-dots" />
              <Icon name="apps" size={20} />
            </div>
            <div className="share-title">Drag &amp; Drop</div>
            <p className="hint share-hint">Zieh den Clip in einen Discord-Chat, den Explorer oder einen Browser-Upload. Die temporäre Datei wird nach 24 Stunden entfernt.</p>
            <div className="share-drop" onPointerDown={dragOut(() => [result.path], (e) => notify(String(e), true))} title="Ziehen zum Teilen">
              {clip.thumbnail ? <img src={clip.thumbnail} alt="" draggable={false} /> : <div className="share-ph" />}
              <span className="share-badge">
                {formatTimecode(result.duration_seconds)} · {formatBytes(result.size_bytes)}
              </span>
            </div>
            <div className="share-actions">
              <span className="share-file" title={result.path}>
                {result.file_name}
              </span>
              <button className="btn ghost sm" onClick={() => void api.reveal(result.path)}>
                <Icon name="folder" /> Im Ordner
              </button>
              <button
                className="btn ghost sm"
                onClick={() =>
                  void api.copyClip(result.path).then(
                    () => notify("In Zwischenablage kopiert"),
                    (e) => notify(String(e), true),
                  )
                }
              >
                <Icon name="copy" /> Kopieren
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
