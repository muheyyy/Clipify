import { useEffect, useMemo, useState } from "react";
import { dragOut } from "../lib/mixer";
import { api } from "../lib/bridge";
import { formatBytes, formatDuration, formatRelativeTime } from "../lib/format";
import type { AppSettings, ClipMetadata } from "../lib/types";
import type { EngineStats, ForegroundGame } from "../lib/types";
import { QUALITY_PRESETS, matchPreset, uiPrefs } from "../lib/theme";
import { ClipViewer } from "./ClipViewer";
import { Icon, Keys, Seg } from "./ui";

type Filter = "all" | "fav";
type Sort = "new" | "old" | "long" | "big";

export function ClipsView({
  clips,
  settings,
  stats,
  recording,
  onToggleRecording,
  onSaveClip,
  onPatch,
  showMeta,
  onChanged,
  notify,
}: {
  clips: ClipMetadata[];
  settings: AppSettings;
  stats: EngineStats | null;
  recording: boolean;
  onToggleRecording: () => void;
  onSaveClip: () => void;
  onPatch: (p: Partial<AppSettings>) => Promise<void>;
  showMeta: boolean;
  onChanged: () => void;
  notify: (msg: string, error?: boolean) => void;
}) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [sort, setSort] = useState<Sort>("new");
  const [open, setOpen] = useState<string | null>(null);
  const [activity, setActivity] = useState<ForegroundGame | null>(null);
  const ui = uiPrefs(settings);
  const en = ui.language === "en";

  useEffect(() => {
    let active = true;
    const poll = () => void api.foregroundGame().then((game) => {
      if (active && game && !/^(clipify|explorer|dwm)\.exe$/i.test(game.exe)) setActivity(game);
    }).catch(() => undefined);
    poll();
    const timer = window.setInterval(poll, 2500);
    return () => { active = false; window.clearInterval(timer); };
  }, []);

  const cyclePreset = () => {
    const current = QUALITY_PRESETS.findIndex((p) => p.id === matchPreset(settings));
    const next = QUALITY_PRESETS[(current + 1) % QUALITY_PRESETS.length];
    void onPatch({ outputHeight: next.outputHeight, targetFps: next.targetFps, bitrateKbps: next.bitrateKbps });
  };
  const activePreset = matchPreset(settings);
  const presetLabel = en ? activePreset.toUpperCase() : (QUALITY_PRESETS.find((p) => p.id === activePreset)?.label ?? "Eigene").toUpperCase();
  const recovering = stats?.state === "recovering";
  const buffering = stats?.state === "buffering";
  const captureLabel = recovering ? (en ? "Reconnecting display…" : "Bildschirm wird neu verbunden…")
    : buffering ? (en ? "Starting capture…" : "Aufnahme startet…")
    : recording ? `${en ? "Recording" : "Aufnahme läuft"} · ${Math.round(stats?.buffered_seconds ?? 0)}s`
    : (en ? "Capture paused" : "Aufnahme pausiert");
  const dashboard = <div className="capture-dashboard">
    <button className={`capture-state ${recording && !recovering ? "live" : ""}`} onClick={onToggleRecording}><span className="dot" />{captureLabel}</button>
    <div className="capture-activity"><Icon name="game" /><span>{activity ? (en ? "Activity" : "Aktivität") : (en ? "Recent game" : "Letztes Spiel")}</span><strong>{activity?.title || clips.find((c) => c.game)?.game || (en ? "No game detected" : "Kein Spiel erkannt")}</strong></div>
    <button className="capture-preset" onClick={cyclePreset} title={en ? "Switch quality preset and restart recording" : "Qualität wechseln und Aufnahme neu starten"}><span>{en ? "Quality" : "Qualität"}</span><strong>{presetLabel}</strong><small>{settings.outputHeight ? `${settings.outputHeight}p` : (en ? "Native" : "Nativ")} · {settings.targetFps} fps</small></button>
    <button className="btn primary" disabled={!recording || recovering || buffering} onClick={onSaveClip}><Icon name="record" size={12} />{en ? "Save clip" : "Clip speichern"}</button>
  </div>;

  const list = useMemo(() => {
    const q = query.trim().toLowerCase();
    const out = clips.filter(
      (c) =>
        (filter === "all" || c.favorite) &&
        (!q || c.title.toLowerCase().includes(q) || (c.game ?? "").toLowerCase().includes(q)),
    );
    const cmp: Record<Sort, (a: ClipMetadata, b: ClipMetadata) => number> = {
      new: (a, b) => b.created_unix_ms - a.created_unix_ms,
      old: (a, b) => a.created_unix_ms - b.created_unix_ms,
      long: (a, b) => b.duration_seconds - a.duration_seconds,
      big: (a, b) => b.size_bytes - a.size_bytes,
    };
    return out.sort(cmp[sort]);
  }, [clips, query, filter, sort]);

  const total = clips.reduce((n, c) => n + c.size_bytes, 0);
  const index = list.findIndex((c) => c.path === open);

  const toggleFav = async (c: ClipMetadata) => {
    await api.favorite(c.path, !c.favorite);
    onChanged();
  };
  const remove = async (c: ClipMetadata) => {
    if (!confirm(en ? `Permanently delete "${c.title}"?` : `"${c.title}" endgültig löschen?`)) return;
    try {
      await api.deleteClip(c.path);
      notify(en ? "Clip deleted" : "Clip gelöscht");
      onChanged();
    } catch (e) {
      notify(String(e), true);
    }
  };

  if (clips.length === 0) {
    return (
      <div className="page">
        {dashboard}
        <div className="empty">
          <h2>Noch keine Clips</h2>
          <div>
            Drücke <Keys combo={settings.hotkeySave} />, um die letzten {settings.bufferSeconds} Sekunden zu
            speichern.
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="page">
      {dashboard}
      <div className="toolbar">
        <div className="library-title"><h1>{en ? "All clips" : "Alle Clips"} <span>({clips.length})</span></h1><p>{en ? "Your saved moments, ready to edit and share." : "Deine Clips zum Bearbeiten und Teilen."}</p></div>
        <input
          className="input"
          placeholder={en ? "Search clips" : "Clips suchen"}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <Seg<Filter>
          value={filter}
          onChange={setFilter}
          options={[
            { value: "all", label: en ? "All" : "Alle" },
            { value: "fav", label: en ? "Favorites" : "Favoriten" },
          ]}
        />
        <select className="select" value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
          <option value="new">{en ? "Newest" : "Neueste"}</option>
          <option value="old">{en ? "Oldest" : "Älteste"}</option>
          <option value="long">{en ? "Longest" : "Längste"}</option>
          <option value="big">{en ? "Largest" : "Größte"}</option>
        </select>
        <div style={{ flex: 1 }} />
        <span className="meta-line">
          {clips.length} Clips · {formatBytes(total)}
        </span>
        <button className="btn ghost" onClick={() => void api.openFolder()}>
          <Icon name="folder" /> {en ? "Folder" : "Ordner"}
        </button>
      </div>

      <div className="grid">
        {list.map((c) => (
          <div
            key={c.id}
            className="card"
            onClick={() => setOpen(c.path)}
            onPointerDown={dragOut(() => [c.path])}
            title={en ? "Click to open · drag to share" : "Klicken zum Öffnen · Ziehen zum Teilen"}
          >
            <div
              className="thumb"
              style={c.thumbnail ? { backgroundImage: `url("${c.thumbnail}")` } : undefined}
            >
              <span className="badge">{formatDuration(c.duration_seconds)}</span>
              <div className="card-actions" onClick={(e) => e.stopPropagation()}>
                <button
                  className={c.favorite ? "on" : ""}
                  title="Favorit"
                  onClick={() => void toggleFav(c)}
                >
                  <Icon name="star" size={14} />
                </button>
                <button title="Löschen" onClick={() => void remove(c)}>
                  <Icon name="trash" size={14} />
                </button>
              </div>
            </div>
            {showMeta && (
              <div className="card-body">
                <div className="card-eyebrow">{c.game || (en ? "Desktop capture" : "Desktop-Aufnahme")}</div>
                <div className="card-title">{c.title}</div>
                <div className="card-sub">
                  <span>{formatRelativeTime(c.created_unix_ms, ui.language)}</span>
                  <span>·</span>
                  <span>{formatBytes(c.size_bytes)}</span>
                  {c.game && (
                    <>
                      <span>·</span>
                      <span>{c.game}</span>
                    </>
                  )}
                </div>
              </div>
            )}
          </div>
        ))}
      </div>

      {index >= 0 && (
        <ClipViewer
          clip={list[index]}
          autoPlay={ui.autoPlayClips}
          onClose={() => { setOpen(null); onChanged(); }}
          onPrev={index > 0 ? () => setOpen(list[index - 1].path) : undefined}
          onNext={index < list.length - 1 ? () => setOpen(list[index + 1].path) : undefined}
          onChanged={onChanged}
          onDeleted={() => {
            setOpen(null);
            onChanged();
          }}
          notify={notify}
        />
      )}
    </div>
  );
}
