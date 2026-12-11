import { useEffect, useRef, useState } from "react";
import { api, assetUrl } from "../lib/bridge";
import { formatBytes, formatTimecode } from "../lib/format";
import { dragOut, useTrackMixer } from "../lib/mixer";
import type { ClipMetadata } from "../lib/types";
import { SharePanel } from "./SharePanel";
import { Icon, Slider } from "./ui";

const savedRange = (clip: ClipMetadata): [number, number] => [
  clip.trim_start_seconds ?? 0,
  clip.trim_end_seconds ?? clip.duration_seconds ?? 1,
];

const trackColor = (name: string): string | undefined => {
  const label = name.toLowerCase();
  if (/mic|mikrofon/.test(label)) return "#ff9b35";
  if (label.includes("media")) return "#35c878";
  if (label.includes("chat")) return "#4d9dff";
  if (label.includes("gaming") || label.includes("game")) return "#f15a5a";
  return undefined;
};

export function ClipViewer({
  clip,
  autoPlay,
  onClose,
  onPrev,
  onNext,
  onChanged,
  onDeleted,
  notify,
}: {
  clip: ClipMetadata;
  autoPlay: boolean;
  onClose: () => void;
  onPrev?: () => void;
  onNext?: () => void;
  onChanged: () => void;
  onDeleted: () => void;
  notify: (msg: string, error?: boolean) => void;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const [dur, setDur] = useState(clip.duration_seconds || 1);
  const [time, setTime] = useState(0);
  const [range, setRange] = useState<[number, number]>(() => savedRange(clip));
  const [busy, setBusy] = useState(false);
  const [title, setTitle] = useState(clip.title);
  const [editing, setEditing] = useState(false);
  const [sharing, setSharing] = useState(false);
  const mixer = useTrackMixer(video, clip.path, clip.has_audio);

  useEffect(() => {
    setRange(savedRange(clip));
    setTitle(clip.title);
    setEditing(false);
    setSharing(false);
  }, [clip.path]);

  // Save edit points on the source clip; dragging never writes a second video.
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void api.setClipTrim(clip.path, range[0], range[1]).catch((e) => notify(String(e), true));
    }, 500);
    return () => window.clearTimeout(timer);
  }, [clip.path, range[0], range[1]]);

  const close = () => {
    void api.setClipTrim(clip.path, range[0], range[1]).then(onClose, (e) => {
      notify(String(e), true);
      onClose();
    });
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (editing || sharing) return;
      if (e.key === "Escape") close();
      if (e.key === "ArrowLeft" && e.altKey) onPrev?.();
      if (e.key === "ArrowRight" && e.altKey) onNext?.();
      if (e.key === "i") setRange(([, b]) => [Math.min(video.current?.currentTime ?? 0, b - 0.5), b]);
      if (e.key === "o") setRange(([a]) => [a, Math.max(video.current?.currentTime ?? dur, a + 0.5)]);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, onPrev, onNext, editing, sharing, dur, range]);

  // Keep playback inside the selection.
  const onTime = () => {
    const v = video.current;
    if (!v) return;
    setTime(v.currentTime);
    if (v.currentTime >= range[1] && !v.paused) {
      v.currentTime = range[0];
    }
  };

  const pct = (t: number) => `${(t / dur) * 100}%`;
  const timeAt = (clientX: number) => {
    const r = track.current!.getBoundingClientRect();
    return Math.max(0, Math.min(dur, ((clientX - r.left) / r.width) * dur));
  };
  const drag = (which: 0 | 1) => (e: React.PointerEvent) => {
    e.stopPropagation();
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const t = timeAt(ev.clientX);
      setRange(([a, b]) => (which === 0 ? [Math.min(t, b - 0.5), b] : [a, Math.max(t, a + 0.5)]));
      if (video.current) video.current.currentTime = t;
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const trimmed = range[0] > 0.05 || range[1] < dur - 0.05;

  const run = async (fn: () => Promise<unknown>, ok: string) => {
    setBusy(true);
    try {
      await fn();
      notify(ok);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="overlay" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div className="viewer">
        <div className="viewer-head">
          {editing ? (
            <input
              className="input"
              style={{ flex: 1 }}
              autoFocus
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  setEditing(false);
                  if (title.trim() && title !== clip.title)
                    void run(async () => {
                      await api.rename(clip.path, title.trim());
                      onChanged();
                    }, "Umbenannt");
                }
                if (e.key === "Escape") {
                  setTitle(clip.title);
                  setEditing(false);
                }
              }}
            />
          ) : (
            <div className="title" onDoubleClick={() => setEditing(true)} title="Doppelklick zum Umbenennen">
              {clip.title}
            </div>
          )}
          <span
            className="drag-handle"
            title="Ziehen, um den Clip in Discord, Explorer, Browser … abzulegen"
            onPointerDown={dragOut(() => [clip.path])}
          >
            <Icon name="grip" />
          </span>
          <span className="meta-line">
            {clip.width}×{clip.height} · {Math.round(clip.fps)} fps · {formatBytes(clip.size_bytes)}
          </span>
          <button className="btn icon ghost" disabled={!onPrev} onClick={onPrev} title="Vorheriger (Alt+←)">
            <Icon name="chevL" />
          </button>
          <button className="btn icon ghost" disabled={!onNext} onClick={onNext} title="Nächster (Alt+→)">
            <Icon name="chevR" />
          </button>
          <button className="btn icon ghost" onClick={close} title="Schließen (Esc)">
            <Icon name="x" />
          </button>
        </div>

        <video
          ref={video}
          key={clip.path}
          src={clip.preview_url ?? assetUrl(clip.path)}
          controls
          autoPlay={autoPlay}
          onLoadedMetadata={(e) => {
            const d = e.currentTarget.duration;
            if (Number.isFinite(d) && d > 0) {
              setDur(d);
              setRange(([a, b]) => [a, Math.min(b, d) || d]);
            }
          }}
          onTimeUpdate={onTime}
        />

        <div className="trim">
          <div
            className="trim-track"
            ref={track}
            onPointerDown={(e) => {
              if (video.current) video.current.currentTime = timeAt(e.clientX);
            }}
          >
            <div className="trim-sel" style={{ left: pct(range[0]), width: pct(range[1] - range[0]) }} />
            <div className="trim-handle" style={{ left: pct(range[0]) }} onPointerDown={drag(0)} />
            <div className="trim-handle" style={{ left: pct(range[1]) }} onPointerDown={drag(1)} />
            <div className="trim-head" style={{ left: pct(time) }} />
          </div>
          <div className="trim-labels">
            <span>{formatTimecode(range[0])}</span>
            <span>Auswahl {formatTimecode(range[1] - range[0])} · I / O setzt Start / Ende</span>
            <span>{formatTimecode(range[1])}</span>
          </div>
        </div>

        {mixer.state !== "idle" && (
          <div className="mixer">
            <div className="mixer-head">
              <b>Tonspuren</b>
              {mixer.state === "loading" && <small>wird geladen …</small>}
              {mixer.state === "error" && <small>Spuren konnten nicht geladen werden – Wiedergabe über das Video.</small>}
              {mixer.dirty && (
                <button className="btn ghost sm" onClick={mixer.reset}>
                  Zurücksetzen
                </button>
              )}
            </div>
            {mixer.tracks.map((t, i) => (
              <div key={t.index} className={`mixer-row ${t.muted ? "muted" : ""}`} style={{ "--track-color": trackColor(t.name) ?? "var(--accent)" } as React.CSSProperties}>
                <span className="track-no">{i + 1}</span>
                <span className="mixer-icon" title={t.name}><Icon name={t.icon || (/mic|mikrofon/i.test(t.name) ? "mic" : /chat/i.test(t.name) ? "chat" : /media|music/i.test(t.name) ? "music" : /gam|spiel/i.test(t.name) ? "game" : "speaker")} /></span>
                <span className="mixer-name" title={t.name}>
                  {t.name}
                </span>
                <button
                  className={`btn icon ghost sm ${t.muted ? "on-danger" : ""}`}
                  title={t.muted ? "Stummschaltung aufheben" : "Stumm"}
                  onClick={() => mixer.set(i, { muted: !t.muted })}
                >
                  M
                </button>
                <button
                  className={`btn icon ghost sm ${t.solo ? "on" : ""}`}
                  title="Solo"
                  onClick={() => mixer.set(i, { solo: !t.solo })}
                >
                  S
                </button>
                <Slider
                  value={t.volume}
                  min={0}
                  max={200}
                  step={5}
                  width={220}
                  live
                  resetTo={100}
              format={(v) => `${v} %`}
                  onCommit={(volume) => mixer.set(i, { volume })}
                />
              </div>
            ))}
          </div>
        )}

        <div className="viewer-foot">
          <button
            className="btn primary"
            disabled={!trimmed || busy}
            onClick={() =>
              void run(async () => {
                await api.setClipTrim(clip.path, range[0], range[1]);
                onChanged();
              }, "Auswahl am Originalclip gespeichert")
            }
          >
            <Icon name="scissors" /> Auswahl speichern
          </button>
          <button
            className="btn primary"
            disabled={busy}
            title="Auswahl mit deinem Spur-Mix exportieren (Original, 10, 50 oder 100 MB) und per Drag & Drop teilen"
            onClick={() => setSharing(true)}
          >
            <Icon name="download" /> Exportieren &amp; teilen
          </button>
          <button
            className="btn"
            onClick={() =>
              void run(async () => {
                await api.favorite(clip.path, !clip.favorite);
                onChanged();
              }, clip.favorite ? "Aus Favoriten entfernt" : "Zu Favoriten hinzugefügt")
            }
          >
            <Icon name="star" /> {clip.favorite ? "Favorit" : "Merken"}
          </button>
          <button className="btn" onClick={() => setEditing(true)}>
            <Icon name="edit" /> Umbenennen
          </button>
          <div style={{ flex: 1 }} />
          <button className="btn ghost" onClick={() => void run(() => api.copyClip(clip.path), "In Zwischenablage kopiert")}>
            <Icon name="copy" /> Kopieren
          </button>
          <button className="btn ghost" onClick={() => void api.reveal(clip.path)}>
            <Icon name="folder" /> Im Ordner
          </button>
          <button
            className="btn ghost danger"
            onClick={async () => {
              if (!confirm(`"${clip.title}" endgültig löschen?`)) return;
              try {
                await api.deleteClip(clip.path);
                notify("Clip gelöscht");
                onDeleted();
              } catch (e) {
                notify(String(e), true);
              }
            }}
          >
            <Icon name="trash" /> Löschen
          </button>
        </div>
        {sharing && (
          <SharePanel
            clip={clip}
            range={range}
            gains={mixer.gainsFor}
            onClose={() => setSharing(false)}
            notify={notify}
          />
        )}
      </div>
    </div>
  );
}
