import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { ClipsView } from "./components/ClipsView";
import { SettingsView } from "./components/SettingsView";
import { Icon } from "./components/ui";
import { api, CHANNELS, DEFAULT_SETTINGS, invoke, listen } from "./lib/bridge";
import { formatDuration } from "./lib/format";
import { playSaveSound } from "./lib/sound";
import { applyLanguage } from "./lib/i18n";
import { applyUi, uiPrefs } from "./lib/theme";
import { checkGitHubRelease, type UpdateState } from "./lib/update";
import type { AppSettings, ClipMetadata, ClipSavedPayload, EngineStats } from "./lib/types";

/** Settings that only take effect when the capture engine restarts. */
const RESTART_KEYS: (keyof AppSettings)[] = [
  "targetFps",
  "bitrateKbps",
  "codec",
  "monitorIndex",
  "outputHeight",
  "streamerOutputDeviceId",
];

/** Track layout without volumes: volume edits apply live, the rest restarts. */
const trackLayout = (s: AppSettings) =>
    JSON.stringify(s.audioTracks.map((t) => [t.enabled, t.name, t.source, t.apps, t.deviceId, t.noiseSuppression, t.sendToStream, t.streamVolume, t.sendToMonitor, t.monitorVolume]));

type Toast = { id: number; msg: string; error?: boolean };

export default function App() {
  const isHud = new URLSearchParams(location.search).has("hud");
  return isHud ? <Hud /> : <Main />;
}

window.addEventListener("error", (event) => {
  void invoke("report_frontend_error", { message: `${event.message}\n${event.error?.stack ?? ""}` }).catch(() => undefined);
});
window.addEventListener("unhandledrejection", (event) => {
  void invoke("report_frontend_error", { message: `Unhandled rejection: ${String(event.reason)}` }).catch(() => undefined);
});

function Main() {
  const [tab, setTab] = useState<"clips" | "settings">("clips");
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [stats, setStats] = useState<EngineStats | null>(null);
  const [clips, setClips] = useState<ClipMetadata[]>([]);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [update, setUpdate] = useState<UpdateState | null>(null);
  const [restarting, setRestarting] = useState(false);
  const restartRef = useRef(false);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;

  const notify = useCallback((msg: string, error = false) => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t.slice(-3), { id, msg, error }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), error ? 6000 : 2800);
  }, []);

  const refreshClips = useCallback(() => {
    api.clips().then(setClips).catch((e) => notify(String(e), true));
  }, [notify]);

  const checkUpdates = useCallback(async () => {
    setUpdate({ status: "checking" });
    const installed = await getVersion().catch(() => null);
    if (!installed) {
      setUpdate({ status: "error", message: "Could not read the installed version" });
      return;
    }
    setUpdate(await checkGitHubRelease(installed));
  }, []);

  useEffect(() => {
    void checkUpdates();
    const timer = window.setInterval(() => void checkUpdates(), 24 * 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [checkUpdates]);

  // Boot: settings, clips, live events.
  useEffect(() => {
    api.getSettings().then(async (s) => {
      setSettings(s);
      // Old ClipFlow features that relied on the removed UI loops are turned
      // off so they can't silently gate the buffer.
      if (s.privacyPauseWhenUnfocused || s.adaptiveEco || s.autoSwitchProfiles) {
        setSettings(
          await api.updateSettings({ privacyPauseWhenUnfocused: false, adaptiveEco: false, autoSwitchProfiles: false }),
        );
      }
      if (s.autoCleanupDays > 0) {
        await invoke<number>("cleanup_old_clips", { days: s.autoCleanupDays }).catch(() => 0);
      }
      refreshClips();
    });
    api.stats().then(setStats).catch(() => undefined);

    const subs = [
      listen<EngineStats>(CHANNELS.stats, setStats),
      listen<EngineStats>(CHANNELS.bufferState, setStats),
      listen<AppSettings>(CHANNELS.settings, setSettings),
      listen<string>(CHANNELS.error, (m) => notify(m, true)),
      listen<null>(CHANNELS.clipsChanged, () => refreshClips()),
      listen<string>(CHANNELS.screenshot, () => notify("Screenshot gespeichert")),
      listen<ClipSavedPayload>(CHANNELS.clipSaved, (p) => {
        if (settingsRef.current.playSaveSound) playSaveSound();
        notify(`Clip gespeichert · ${formatDuration(p.clip.duration_seconds)}`);
        setClips((c) => [p.clip, ...c.filter((x) => x.path !== p.clip.path)]);
      }),
    ];
    return () => subs.forEach((p) => void p.then((un) => un()));
  }, [notify, refreshClips]);

  // Appearance follows settings.ui (and the OS theme when set to "system").
  useEffect(() => {
    const prefs = uiPrefs(settings);
    applyUi(prefs);
    const mq = window.matchMedia?.("(prefers-color-scheme: light)");
    const on = () => applyUi(prefs);
    mq?.addEventListener("change", on);
    return () => mq?.removeEventListener("change", on);
  }, [settings]);

  useLayoutEffect(() => applyLanguage(uiPrefs(settings).language), [settings.ui]);

  const recording = !!stats && stats.state !== "idle" && stats.state !== "error";

  // Overlay visibility follows the recording state.
  useEffect(() => {
    void api.setHud(settings.hudEnabled && recording).catch(() => undefined);
  }, [settings.hudEnabled, recording]);

  const patch = useCallback(
    async (p: Partial<AppSettings>) => {
      const restartRequest = RESTART_KEYS.some((k) => k in p) || "audioTracks" in p;
      if (restartRef.current && restartRequest) return;
      if (restartRequest) restartRef.current = true;
      try {
        const prev = settingsRef.current;
        const next = await api.updateSettings(p);
        setSettings(next);
        const needsRestart =
          RESTART_KEYS.some((k) => k in p) || ("audioTracks" in p && trackLayout(prev) !== trackLayout(next));
        const live = await api.stats().catch(() => null);
        if (needsRestart && live && live.state !== "idle") {
          setRestarting(true);
          try {
            setStats(await api.stop());
            if (["targetFps", "bitrateKbps", "codec", "outputHeight"].some((k) => k in p)) {
              await new Promise<void>((resolve) => window.setTimeout(resolve, 3_000));
            }
            setStats(await api.start(next));
            notify("Aufnahme mit neuen Einstellungen neu gestartet");
          } finally {
            setRestarting(false);
          }
        }
      } catch (e) {
        notify(String(e), true);
      } finally {
        if (restartRequest) restartRef.current = false;
      }
    },
    [notify],
  );

  const toggleRecording = async () => {
    if (restartRef.current) return;
    try {
      setStats(recording ? await api.stop() : await api.start(settings));
    } catch (e) {
      notify(String(e), true);
    }
  };

  const saveClip = async () => {
    try {
      await api.saveClip();
    } catch (e) {
      notify(String(e), true);
    }
  };

  return (
    <div className="app">
      <header className="titlebar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <span className="brand-mark" />
          Clipify
        </div>
        <div className="tabs" role="tablist" style={{ marginLeft: 12 }}>
          <button role="tab" aria-selected={tab === "clips"} onClick={() => setTab("clips")}>
            Clips
          </button>
          <button role="tab" aria-selected={tab === "settings"} onClick={() => setTab("settings")}>
            Einstellungen
          </button>
        </div>
        <div className="spacer" data-tauri-drag-region />

        {settings.audioTracks.some((t) => t.enabled && (t.source === "mic" || t.source === "input")) && (
          <button
            className="btn icon ghost"
            title={settings.micMuted ? "Mikrofon aktivieren" : "Mikrofon stummschalten"}
            onClick={() => void api.toggleMic()}
            style={settings.micMuted ? { color: "var(--danger)" } : undefined}
          >
            <Icon name={settings.micMuted ? "micOff" : "mic"} />
          </button>
        )}
        <button className="btn icon ghost" title="Screenshot" onClick={() => void api.screenshot()}>
          <Icon name="camera" />
        </button>
        <div className="winctl">
          <button onClick={() => void api.win.minimize()} aria-label="Minimieren">
            <Icon name="min" size={14} />
          </button>
          <button onClick={() => void api.win.maximize()} aria-label="Maximieren">
            <Icon name="max" size={12} />
          </button>
          <button
            className="close"
            aria-label="Schließen"
            onClick={() => void (settings.minimizeToTray ? api.win.hide() : api.quit())}
          >
            <Icon name="x" size={14} />
          </button>
        </div>
      </header>

      {update?.status === "available" && <div className="update-banner">
        <span>Clipify {update.version} {uiPrefs(settings).language === "en" ? "is available" : "ist verfügbar"}</span>
        <button className="btn" onClick={() => void api.openReleasesPage()}>{uiPrefs(settings).language === "en" ? "View release" : "Release ansehen"}</button>
      </div>}
      <main>
        {tab === "clips" ? (
          <ClipsView
            clips={clips}
            settings={settings}
            stats={stats}
            recording={recording}
            restarting={restarting}
            onToggleRecording={toggleRecording}
            onSaveClip={saveClip}
            onPatch={patch}
            showMeta={uiPrefs(settings).showMeta}
            onChanged={refreshClips}
            notify={notify}
          />
        ) : (
          <SettingsView settings={settings} stats={stats} patch={patch} update={update} checkUpdates={checkUpdates} />
        )}
      </main>

      <div className="toasts">
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.error ? "error" : ""}`}>
            <span className="dot" />
            {t.msg}
          </div>
        ))}
      </div>
    </div>
  );
}

/** Tiny always-on-top recording pill (separate "hud" window). */
function Hud() {
  useEffect(() => {
    document.documentElement.classList.add("hud");
    api.getSettings().then((s) => applyUi(uiPrefs(s))).catch(() => undefined);
  }, []);
  return (
    <div className="hud" data-tauri-drag-region>
      <span className="dot" />
      RUNNING
    </div>
  );
}
