import { useEffect, useRef, useState } from "react";
import { api } from "../lib/bridge";
import type { AppSettings, AudioApp, AudioDevice, AudioSource, AudioTrackSetting } from "../lib/types";
import { Icon, Seg, Slider, Switch } from "./ui";
import { uiPrefs } from "../lib/theme";

export const MAX_TRACKS = 6;

const SOURCES: { value: AudioSource; label: string }[] = [
  { value: "mic", label: "Mikrofon" },
  { value: "input", label: "Audioeingang" },
  { value: "system", label: "Ganzer PC" },
  { value: "device", label: "Audioausgang" },
  { value: "apps", label: "Anwendungen" },
];

const SOURCE_ICON: Record<AudioSource, string> = { mic: "mic", input: "mic", system: "speaker", device: "speaker", apps: "apps" };
const ICONS = [
  { value: "game", label: "Spiel" }, { value: "chat", label: "Chat" },
  { value: "music", label: "Musik" }, { value: "mic", label: "Mikrofon" },
  { value: "speaker", label: "Lautsprecher" }, { value: "apps", label: "Apps" },
] as const;
const suggestedIcon = (name: string, source: AudioSource) =>
  /mic|mikrofon/i.test(name) || source === "mic" || source === "input" ? "mic"
    : /chat|discord/i.test(name) ? "chat"
    : /media|music|spotify/i.test(name) ? "music"
    : /gam|spiel|valorant/i.test(name) ? "game"
    : SOURCE_ICON[source];

const newId = () => `t${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

/**
 * Settings → Audio: a list of freely named tracks. Each enabled track is
 * recorded into its own audio stream of the clip, so the editor can balance
 * mic, game, Discord, music … afterwards.
 */
export function AudioTracks({
  settings,
  patch,
}: {
  settings: AppSettings;
  patch: (p: Partial<AppSettings>) => Promise<void>;
}) {
  const tracks = settings.audioTracks;
  const en = uiPrefs(settings).language === "en";
  const [apps, setApps] = useState<AudioApp[] | null>(null);
  const [devices, setDevices] = useState<AudioDevice[] | null>(null);
  const autoSelected = useRef(false);
  const [open, setOpen] = useState<string | null>(null);

  const save = (next: AudioTrackSetting[]) => void patch({ audioTracks: next });
  const update = (id: string, p: Partial<AudioTrackSetting>) =>
    save(tracks.map((t) => (t.id === id ? { ...t, ...p } : t)));

  useEffect(() => {
    if (open && apps === null) void api.audioApps().then(setApps).catch(() => setApps([]));
  }, [open, apps]);

  useEffect(() => {
    if (devices === null) void api.audioDevices().then(setDevices).catch(() => setDevices([]));
  }, [devices]);

  useEffect(() => {
    if (!devices || autoSelected.current) return;
    autoSelected.current = true;
    if (settings.streamerOutputDeviceId) return;
    const cable = devices.find((d) => d.kind === "render" && /cable input/i.test(d.name));
    if (cable) void patch({ streamerOutputDeviceId: cable.id });
  }, [devices, settings.streamerOutputDeviceId, patch]);

  const add = () => {
    const t: AudioTrackSetting = {
      id: newId(),
      icon: "apps",
      name: `Tonspur ${tracks.length + 1}`,
      source: "apps",
      deviceId: "",
      noiseSuppression: false,
      sendToStream: true,
      streamVolume: 100,
      sendToMonitor: true,
      monitorVolume: 100,
      apps: [],
      volume: 100,
      enabled: tracks.filter((track) => track.enabled).length < MAX_TRACKS,
    };
    save([...tracks, t]);
    setOpen(t.id);
  };

  const addChannel = (name: string) => {
    if (tracks.length >= 12) return;
    const sonar = devices?.find((d) => d.kind === "render" && /steelseries.*sonar/i.test(d.name) && new RegExp(`\\b${name}\\b`, "i").test(d.name));
    const t: AudioTrackSetting = {
      id: newId(), name, icon: suggestedIcon(name, sonar ? "device" : "apps"), source: sonar ? "device" : "apps",
      deviceId: sonar?.id ?? "", apps: [], volume: 100, enabled: tracks.filter((track) => track.enabled).length < MAX_TRACKS,
      noiseSuppression: name === "Mikrofon", sendToStream: true,
      streamVolume: 100,
      sendToMonitor: true,
      monitorVolume: 100,
    };
    save([...tracks, t]);
    setOpen(t.id);
  };

  const enabled = tracks.filter((t) => t.enabled).length;
  const mixMode = tracks.some((t) => t.enabled && t.source === "system") &&
    tracks.some((t) => t.enabled && (t.source === "apps" || t.source === "device"));

  return (
    <div className="tracks">
      <div className="track-card">
        <div className="track-edit">
          <strong>Persönlicher Mix</strong>
          <p className="hint">Gibt die gewählten Spuren auf deinem Headset oder Lautsprecher wieder. Für SteelSeries Sonar Gaming, Chat, Media und Aux je eine Spur mit dem passenden Audioausgang anlegen.</p>
          <select className="input" value={settings.monitorOutputDeviceId ?? ""} onChange={(e) => void patch({ monitorOutputDeviceId: e.target.value })}>
            <option value="">Persönlicher Mix aus</option>
            {devices?.filter((d) => d.kind === "render").map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
            {settings.monitorOutputDeviceId && !devices?.some((d) => d.id === settings.monitorOutputDeviceId) &&
              <option value={settings.monitorOutputDeviceId}>Nicht verfügbarer Ausgang</option>}
          </select>
          {settings.monitorOutputDeviceId && settings.monitorOutputDeviceId === settings.streamerOutputDeviceId && <p className="hint">Persönlicher Mix und Stream-Mix brauchen verschiedene Ausgänge.</p>}
        </div>
      </div>
      <div className="track-card">
        <div className="track-edit">
          <strong>Stream-Mix</strong>
          <p className="hint">Mischt die ausgewählten Spuren live auf einen Audioausgang. Für OBS oder Discord „CABLE Input“ wählen und dort „CABLE Output“ als Mikrofon einstellen. SteelSeries Ausgänge können als Quellen dienen, solange deren Treiber und Routing funktionieren. Der Stream-Mix läuft, solange der Replay-Puffer aktiv ist.</p>
          <select
            className="input"
            value={settings.streamerOutputDeviceId ?? ""}
            onChange={(e) => void patch({ streamerOutputDeviceId: e.target.value })}
          >
            <option value="">Stream-Mix aus</option>
            {devices?.filter((d) => d.kind === "render").map((d) =>
              <option key={d.id} value={d.id}>{d.name}</option>)}
            {settings.streamerOutputDeviceId && !devices?.some((d) => d.id === settings.streamerOutputDeviceId) &&
              <option value={settings.streamerOutputDeviceId}>Nicht verfügbarer Ausgang</option>}
          </select>
          <button className="btn ghost" onClick={() => setDevices(null)}>Geräte aktualisieren</button>
        </div>
      </div>
      {tracks.map((t, i) => (
        <div key={t.id} className={`track-card ${t.enabled ? "" : "off"}`}>
          <div className="track-row">
            <span className="track-no">{i + 1}</span>
            <span className="track-ico">
              <Icon name={t.icon || suggestedIcon(t.name, t.source)} />
            </span>
            <NameInput value={t.name} onCommit={(name) => update(t.id, { name })} />
            <span className="track-sub">
              {t.source === "apps"
                ? t.apps.length
                  ? t.apps.join(", ")
                  : "keine App gewählt"
                : t.source === "device" || t.source === "input"
                  ? devices?.find((d) => d.id === t.deviceId)?.name || (t.source === "input" ? "Audioeingang wählen" : "Audioausgang wählen")
                  : SOURCES.find((s) => s.value === t.source)?.label}
            </span>
            <Slider
              value={t.volume}
              min={0}
              max={200}
              step={5}
              width={120}
              resetTo={100}
              format={(v) => `${v} %`}
              onCommit={(volume) => update(t.id, { volume })}
            />
            <button
              className={`btn icon ghost ${open === t.id ? "active" : ""}`}
              title="Quelle bearbeiten"
              onClick={() => setOpen(open === t.id ? null : t.id)}
            >
              <Icon name="edit" />
            </button>
            <Switch
              checked={t.enabled}
              onChange={(v) => {
                if (v && enabled >= MAX_TRACKS) return;
                update(t.id, { enabled: v });
              }}
            />
          </div>

          {open === t.id && (
            <div className="track-edit">
              <div className="track-icon-picker" aria-label="Spursymbol">
                <span className="hint">Symbol</span>
                {ICONS.map((icon) => <button key={icon.value} type="button" className={`btn icon ghost ${((t.icon || suggestedIcon(t.name, t.source)) === icon.value) ? "active" : ""}`} title={icon.label} aria-label={icon.label} aria-pressed={(t.icon || suggestedIcon(t.name, t.source)) === icon.value} onClick={() => update(t.id, { icon: icon.value })}><Icon name={icon.value} /></button>)}
              </div>
              <Seg
                value={t.source}
                options={SOURCES}
                onChange={(source) => update(t.id, { source })}
              />
              {t.source === "apps" && (
                <AppPicker
                  value={t.apps}
                  apps={apps}
                  onRefresh={() => {
                    setApps(null);
                  }}
                  onChange={(list) => update(t.id, { apps: list })}
                />
              )}
              {t.source === "device" && (
                <div className="app-picker">
                  <select
                    className="input"
                    value={t.deviceId ?? ""}
                    onChange={(e) => update(t.id, { deviceId: e.target.value })}
                  >
                    <option value="">Audioausgang wählen</option>
                    {devices?.filter((d) => d.kind === "render").map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
                    {t.deviceId && !devices?.some((d) => d.id === t.deviceId) &&
                      <option value={t.deviceId}>Nicht verfügbarer Audioausgang</option>}
                  </select>
                  <button className="btn ghost" onClick={() => setDevices(null)}>Aktualisieren</button>
                  <p className="hint">Nimmt alles auf, was über diesen Windows Audioausgang läuft.</p>
                </div>
              )}
              {t.source === "input" && (
                <div className="app-picker">
                  <select className="input" value={t.deviceId ?? ""} onChange={(e) => update(t.id, { deviceId: e.target.value })}>
                    <option value="">Audioeingang wählen</option>
                    {devices?.filter((d) => d.kind === "capture").map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
                    {t.deviceId && !devices?.some((d) => d.id === t.deviceId) &&
                      <option value={t.deviceId}>Nicht verfügbarer Eingang</option>}
                  </select>
                  <button className="btn ghost" onClick={() => setDevices(null)}>Geräte aktualisieren</button>
                </div>
              )}
              {t.source === "system" && (
                <p className="hint">Alles, was über deine Lautsprecher bzw. dein Headset läuft.</p>
              )}
              {t.source === "mic" && (
                <p className="hint">Standard-Mikrofon von Windows. Stummschalten per Hotkey oder Titelleiste.</p>
              )}
              {(t.source === "mic" || t.source === "input") && (
                <label className="hint">KI-Rauschunterdrückung <Switch checked={!!t.noiseSuppression} onChange={(v) => update(t.id, { noiseSuppression: v })} /></label>
              )}
              <label className="hint">In Stream-Mix <Switch checked={t.sendToStream !== false} onChange={(v) => update(t.id, { sendToStream: v })} /></label>
              {t.sendToStream !== false && (
                <label className="hint">Stream-Lautstärke <Slider value={t.streamVolume ?? 100} min={0} max={200} step={5} width={160} resetTo={100} format={(v) => `${v} %`} onCommit={(streamVolume) => update(t.id, { streamVolume })} /></label>
              )}
              <label className="hint">Im persönlichen Mix <Switch checked={t.sendToMonitor !== false} onChange={(v) => update(t.id, { sendToMonitor: v })} /></label>
              {t.sendToMonitor !== false && (
                <label className="hint">Persönliche Lautstärke <Slider value={t.monitorVolume ?? 100} min={0} max={200} step={5} width={160} resetTo={100} format={(v) => `${v} %`} onCommit={(monitorVolume) => update(t.id, { monitorVolume })} /></label>
              )}
              <div className="track-actions">
                <button
                  className="btn ghost danger"
                  onClick={() => {
                    save(tracks.filter((x) => x.id !== t.id));
                    setOpen(null);
                  }}
                >
                  <Icon name="trash" /> Spur entfernen
                </button>
              </div>
            </div>
          )}
        </div>
      ))}

      <div className="tracks-foot">
        <button className="btn" onClick={add} disabled={tracks.length >= 12}>
          <Icon name="plus" /> Tonspur hinzufügen
        </button>
        <small>
          {enabled} / {MAX_TRACKS} {en ? "active · each track is saved separately in the clip" : "aktiv · jede Spur landet einzeln im Clip"}
          {mixMode && (en ? " · Tip: Whole PC may also include sound from other tracks" : " · Tipp: „Ganzer PC“ kann den Ton der anderen Spuren ebenfalls enthalten")}
        </small>
      </div>
      <div className="tracks-foot">
        <small>Kanäle für Spiel, Chat, Musik oder weitere Apps anlegen:</small>
        {(["Gaming", "Chat", "Media", "Aux"] as const).map((name) =>
          <button key={name} className="btn ghost" disabled={tracks.length >= 12 || tracks.some((t) => t.name === name)} onClick={() => addChannel(name)}>{name}</button>)}
      </div>
    </div>
  );
}

function NameInput({ value, onCommit }: { value: string; onCommit: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const commit = () => {
    const n = v.trim();
    if (!n) setV(value);
    else if (n !== value) onCommit(n);
  };
  return (
    <input
      className="input track-name"
      value={v}
      maxLength={40}
      onChange={(e) => setV(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setV(value);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

function AppPicker({
  value,
  apps,
  onChange,
  onRefresh,
}: {
  value: string[];
  apps: AudioApp[] | null;
  onChange: (v: string[]) => void;
  onRefresh: () => void;
}) {
  const [manual, setManual] = useState("");
  const toggle = (exe: string) =>
    onChange(value.includes(exe) ? value.filter((x) => x !== exe) : [...value, exe]);
  const known = new Set((apps ?? []).map((a) => a.exe));
  const addManual = () => {
    let exe = manual.trim().toLowerCase();
    if (!exe) return;
    if (!exe.endsWith(".exe")) exe += ".exe";
    if (!value.includes(exe)) onChange([...value, exe]);
    setManual("");
  };
  return (
    <div className="app-picker">
      <div className="chips">
        {(apps ?? []).map((a) => (
          <button
            key={a.exe}
            className={`chip ${value.includes(a.exe) ? "on" : ""}`}
            title={a.exe}
            onClick={() => toggle(a.exe)}
          >
            {a.title || a.exe}
          </button>
        ))}
        {value
          .filter((v) => !known.has(v))
          .map((v) => (
            <button key={v} className="chip on" onClick={() => toggle(v)} title="Entfernen">
              {v} ×
            </button>
          ))}
        {apps === null && <span className="hint">Suche Apps mit Ton …</span>}
        {apps?.length === 0 && <span className="hint">Gerade spielt keine App Ton ab.</span>}
      </div>
      <div className="app-manual">
        <input
          className="input"
          placeholder="z. B. discord.exe"
          value={manual}
          onChange={(e) => setManual(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && addManual()}
        />
        <button className="btn" onClick={addManual} disabled={!manual.trim()}>
          Hinzufügen
        </button>
        <button className="btn ghost" onClick={onRefresh} title="Liste aktualisieren">
          Aktualisieren
        </button>
      </div>
      <p className="hint">
        Nimmt nur den Ton dieser Programme auf (inkl. Unterprozesse) – ideal für Discord, Spotify oder ein
        bestimmtes Spiel.
      </p>
    </div>
  );
}
