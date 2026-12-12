/**
 * Thin typed wrapper around the Rust commands. Under Tauri it goes through
 * `window.__TAURI__`; in a plain browser (`npm run dev`) it uses a small
 * in-memory mock so the UI can be designed without the native app.
 */

import type {
  AppSettings,
  AudioApp,
  AudioDevice,
  ClipMetadata,
  ClipTrack,
  EngineStats,
  ForegroundGame,
  MonitorInfo,
  TrimResult,
} from "./types";

type TauriGlobal = {
  core: {
    invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
    convertFileSrc?: (filePath: string, protocol?: string) => string;
  };
  event: {
    listen: <T>(event: string, handler: (e: { payload: T }) => void) => Promise<() => void>;
  };
  window?: {
    getCurrentWindow: () => {
      minimize: () => Promise<void>;
      toggleMaximize: () => Promise<void>;
      hide: () => Promise<void>;
    };
  };
};

declare global {
  interface Window {
    __TAURI__?: TauriGlobal;
  }
}

export const isTauri = (): boolean => typeof window !== "undefined" && !!window.__TAURI__;

export const CHANNELS = {
  clipSaved: "clipflow://clip-saved",
  stats: "clipflow://stats",
  error: "clipflow://error",
  bufferState: "clipflow://buffer-state",
  screenshot: "clipflow://screenshot",
  settings: "clipflow://settings",
  clipsChanged: "clipflow://clips-changed",
  exportProgress: "clipflow://export-progress",
} as const;

export function assetUrl(path: string): string {
  if (!path) return "";
  const convert = window.__TAURI__?.core.convertFileSrc;
  return convert ? convert(path) : path;
}

// ---------------------------------------------------------------------------
// Browser mock (dev only)
// ---------------------------------------------------------------------------

const bus = new Map<string, Set<(p: unknown) => void>>();
const emit = (ch: string, p: unknown) => bus.get(ch)?.forEach((h) => h(p));

export const DEFAULT_SETTINGS: AppSettings = {
  bufferSeconds: 60,
  targetFps: 60,
  bitrateKbps: 12000,
  codec: "h264",
  monitorIndex: 0,
  captureSystemAudio: true,
  captureMicrophone: false,
  outputDir: "C:\\Users\\you\\Videos\\Clipify",
  hotkeySave: "Alt+C",
  hotkeyToggle: "Alt+Shift+C",
  openTrimmerAfterSave: false,
  minimizeToTray: true,
  autostartBuffer: true,
  playSaveSound: true,
  alwaysOnTop: false,
  profiles: [],
  profileMap: [],
  autoSwitchProfiles: false,
  launchAtStartup: false,
  autoCleanupDays: 0,
  organizeByGame: true,
  autosaveOnGameExit: false,
  hudEnabled: false,
  privacyPauseWhenUnfocused: false,
  gameVolume: 100,
  micVolume: 100,
  adaptiveEco: false,
  ecoBatteryThresholdPct: 30,
  ecoRamFreeGbs: 4,
  outputHeight: 1080,
  hotkeyScreenshot: "Alt+Shift+S",
  hotkeyToggleMic: "Alt+Shift+M",
  micMuted: false,
  startMinimized: true,
  saveNotification: true,
  ui: null,
  audioTracks: [
    { id: "system", name: "Spiel & PC", source: "system", apps: [], volume: 100, enabled: true },
    { id: "mic", name: "Mikrofon", source: "mic", apps: [], volume: 100, enabled: true },
  ],
  streamerOutputDeviceId: "",
  monitorOutputDeviceId: "",
};

/** A short sine "beep" WAV so the browser mock can exercise the mixer. */
function mockWav(freq: number, seconds: number): ArrayBuffer {
  const rate = 48000;
  const n = rate * seconds;
  const buf = new ArrayBuffer(44 + n * 4);
  const dv = new DataView(buf);
  const w = (o: number, s: string) => [...s].forEach((c, i) => dv.setUint8(o + i, c.charCodeAt(0)));
  w(0, "RIFF");
  dv.setUint32(4, 36 + n * 4, true);
  w(8, "WAVEfmt ");
  dv.setUint32(16, 16, true);
  dv.setUint16(20, 1, true);
  dv.setUint16(22, 2, true);
  dv.setUint32(24, rate, true);
  dv.setUint32(28, rate * 4, true);
  dv.setUint16(32, 4, true);
  dv.setUint16(34, 16, true);
  w(36, "data");
  dv.setUint32(40, n * 4, true);
  for (let i = 0; i < n; i++) {
    const v = Math.sin((2 * Math.PI * freq * i) / rate) * 3000 * (i % rate < rate / 4 ? 1 : 0);
    dv.setInt16(44 + i * 4, v, true);
    dv.setInt16(46 + i * 4, v, true);
  }
  return buf;
}

const mock = (() => {
  let settings = { ...DEFAULT_SETTINGS };
  let running = true;
  const started = Date.now();
  const games = ["valorant", "cs2", "fortnite", null];
  let clips: ClipMetadata[] = Array.from({ length: 9 }, (_, i) => {
    const hue = (i * 47) % 360;
    const svg = `<svg xmlns='http://www.w3.org/2000/svg' width='320' height='180'><defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'><stop offset='0' stop-color='hsl(${hue},55%,30%)'/><stop offset='1' stop-color='hsl(${(hue + 60) % 360},60%,12%)'/></linearGradient></defs><rect width='320' height='180' fill='url(#g)'/></svg>`;
    return {
      id: `mock-${i}`,
      path: `C:\\Videos\\Clipify\\Clip_${i}.mp4`,
      file_name: `Clip_2026-12-0${(i % 9) + 1}_21-0${i}.mp4`,
      title: `Clip ${i + 1}`,
      duration_seconds: [30, 60, 45, 120, 15, 60, 90, 30, 60][i],
      size_bytes: (20 + i * 13) * 1024 * 1024,
      created_unix_ms: Date.now() - i * 3_600_000 * 7,
      width: 1920,
      height: 1080,
      fps: 60,
      has_audio: true,
      game: games[i % games.length],
      thumbnail: `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`,
      favorite: i === 1,
      tags: [],
    };
  });
  const stats = (): EngineStats => ({
    state: running ? "buffering" : "idle",
    encoder: {
      vendor: "nvenc",
      friendly_name: "NVIDIA NVENC H.264",
      codec: settings.codec,
      hardware: true,
      adapter_name: "Mock GPU",
      dedicated_vram_mb: 8192,
    },
    width: 1920,
    height: 1080,
    target_fps: settings.targetFps,
    bitrate_kbps: settings.bitrateKbps,
    capture_fps: running ? settings.targetFps : 0,
    buffer_seconds: settings.bufferSeconds,
    buffered_seconds: running
      ? Math.min(settings.bufferSeconds, (Date.now() - started) / 1000)
      : 0,
    ring_bytes: 0,
    ring_frames: 0,
    process_rss_bytes: 64 * 1024 * 1024,
    encode_ms_avg: 1.2,
    gpu_submit_ms_avg: 0.3,
    dropped_frames: 0,
    device_resets: 0,
    audio_system: settings.audioTracks.some((t) => t.enabled && t.source !== "mic"),
    audio_mic: settings.audioTracks.some((t) => t.enabled && t.source === "mic"),
    audio_drift_ms: 0,
    audio_error: null,
    privacy_active: false,
    uptime_seconds: (Date.now() - started) / 1000,
    last_error: null,
  });
  setInterval(() => emit(CHANNELS.stats, stats()), 500);

  const handlers: Record<string, (a: Record<string, unknown>) => unknown> = {
    get_settings: () => settings,
    update_settings: (a) => (settings = { ...settings, ...(a.patch as object) }),
    get_engine_stats: stats,
    open_log_folder: () => null,
    get_monitors: (): MonitorInfo[] => [
      { index: 0, name: "\\\\.\\DISPLAY1", width: 2560, height: 1440, refresh_hz: 165, primary: true, adapter: "Mock GPU" },
      { index: 1, name: "\\\\.\\DISPLAY2", width: 1920, height: 1080, refresh_hz: 60, primary: false, adapter: "Mock GPU" },
    ],
    get_foreground_game: (): ForegroundGame => ({ exe: "valorant.exe", title: "VALORANT" }),
    start_replay_buffer: () => ((running = true), stats()),
    stop_replay_buffer: () => ((running = false), stats()),
    get_recorded_clips: () => clips,
    save_instant_replay: () => {
      const c = { ...clips[0], id: `mock-${Date.now()}`, title: "Neuer Clip", created_unix_ms: Date.now() };
      clips = [c, ...clips];
      emit(CHANNELS.clipSaved, { clip: c, flushMs: 32, triggeredBy: "ui" });
      return c;
    },
    delete_clip: (a) => (clips = clips.filter((c) => c.path !== a.path), null),
    set_clip_favorite: (a) =>
      (clips = clips.map((c) => (c.path === a.path ? { ...c, favorite: a.favorite as boolean } : c)), null),
    rename_clip: (a) => a.path,
    set_clip_trim: (a) => {
      clips = clips.map((c) => c.path === a.path ? { ...c, trim_start_seconds: a.startTime as number, trim_end_seconds: a.endTime as number } : c);
      return null;
    },
    trim_clip: (): TrimResult => ({
      path: "x",
      file_name: "x_trim.mp4",
      duration_seconds: 10,
      size_bytes: 1,
      elapsed_ms: 20,
      snapped_start_seconds: 0,
    }),
    get_clip_tracks: (): ClipTrack[] => [
      { index: 0, name: "Spiel & PC" },
      { index: 1, name: "Mikrofon" },
    ],
    get_clip_track_audio: (a) => mockWav((a.index as number) === 0 ? 330 : 550, 30),
    export_clip: async (a): Promise<TrimResult> => {
      for (let i = 1; i <= 10; i++) {
        await new Promise((r) => setTimeout(r, 120));
        emit(CHANNELS.exportProgress, i / 10);
      }
      const mb = a.targetMb as number | null;
      return {
        path: `C:\\Videos\\Clipify\\Clip_0_${mb ? `${mb}MB` : "edit"}.mp4`,
        file_name: `Clip_0_${mb ? `${mb}MB` : "edit"}.mp4`,
        duration_seconds: 12,
        size_bytes: mb ? mb * 1024 * 1024 * 0.93 : 38_000_000,
        elapsed_ms: 640,
        snapped_start_seconds: 0,
      };
    },
    list_audio_apps: (): AudioApp[] => [
      { exe: "discord.exe", title: "Discord" },
      { exe: "spotify.exe", title: "Spotify" },
      { exe: "cs2.exe", title: "Counter-Strike 2" },
    ],
    list_audio_devices: (): AudioDevice[] => [
      { id: "speakers", name: "Speakers", kind: "render", is_default: true },
      { id: "cable-input", name: "CABLE Input (VB-Audio Virtual Cable)", kind: "render", is_default: false },
      { id: "microphone", name: "Microphone", kind: "capture", is_default: true },
      { id: "cable-output", name: "CABLE Output (VB-Audio Virtual Cable)", kind: "capture", is_default: false },
    ],
    start_drag: () => null,
    toggle_mic: () => {
      settings = { ...settings, micMuted: !settings.micMuted };
      emit(CHANNELS.settings, settings);
    },
  };
  return async <T,>(cmd: string, args: Record<string, unknown> = {}): Promise<T> =>
    (handlers[cmd]?.(args) ?? null) as T;
})();

// ---------------------------------------------------------------------------

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (window.__TAURI__) return window.__TAURI__.core.invoke<T>(cmd, args);
  return mock<T>(cmd, args);
}

export async function listen<T>(channel: string, handler: (p: T) => void): Promise<() => void> {
  if (window.__TAURI__) return window.__TAURI__.event.listen<T>(channel, (e) => handler(e.payload));
  const set = bus.get(channel) ?? new Set();
  set.add(handler as (p: unknown) => void);
  bus.set(channel, set);
  return () => set.delete(handler as (p: unknown) => void);
}

export const api = {
  getSettings: () => invoke<AppSettings>("get_settings"),
  updateSettings: (patch: Partial<AppSettings>) => invoke<AppSettings>("update_settings", { patch }),
  stats: () => invoke<EngineStats>("get_engine_stats"),
  monitors: () => invoke<MonitorInfo[]>("get_monitors"),
  foregroundGame: () => invoke<ForegroundGame | null>("get_foreground_game"),
  start: (s: AppSettings) =>
    invoke<EngineStats>("start_replay_buffer", { bufferSeconds: s.bufferSeconds, targetFps: s.targetFps }),
  stop: () => invoke<EngineStats>("stop_replay_buffer"),
  saveClip: () => invoke<ClipMetadata>("save_instant_replay", { triggeredBy: "ui" }),
  screenshot: () => invoke<void>("take_screenshot"),
  toggleMic: () => invoke<void>("toggle_mic"),
  clips: () => invoke<ClipMetadata[]>("get_recorded_clips", { withThumbnails: true }),
  deleteClip: (path: string) => invoke<void>("delete_clip", { path }),
  favorite: (path: string, favorite: boolean) => invoke<void>("set_clip_favorite", { path, favorite }),
  rename: (path: string, newName: string) => invoke<string>("rename_clip", { path, newName }),
  trim: (sourcePath: string, startTime: number, endTime: number) =>
    invoke<TrimResult>("trim_clip", { sourcePath, startTime, endTime, overwrite: false }),
  setClipTrim: (path: string, startTime: number, endTime: number) =>
    invoke<void>("set_clip_trim", { path, startTime, endTime }),
  reveal: (path: string) => invoke<void>("reveal_clip_in_folder", { path }),
  openFolder: () => invoke<void>("open_output_folder"),
  openLogFolder: () => invoke<void>("open_log_folder"),
  openReleasesPage: () => invoke<void>("open_releases_page"),
  copyClip: (path: string) => invoke<void>("copy_clip_to_clipboard", { path }),
  setHud: (visible: boolean) => invoke<void>("set_hud_visible", { visible }),
  quit: () => invoke<void>("quit_app"),
  clipTracks: (path: string) => invoke<ClipTrack[]>("get_clip_tracks", { path }),
  /** WAV bytes of one audio track (binary IPC). */
  clipTrackAudio: (path: string, index: number) =>
    invoke<ArrayBuffer | number[]>("get_clip_track_audio", { path, index }).then((r) =>
      r instanceof ArrayBuffer ? r : new Uint8Array(r).buffer,
    ),
  /** `targetMb` = null keeps the original quality (lossless video copy). */
  exportClip: (sourcePath: string, startTime: number, endTime: number, gains: number[], targetMb: number | null, fileName: string) =>
    invoke<TrimResult>("export_clip", { sourcePath, startTime, endTime, gains, targetMb, fileName }),
  audioApps: () => invoke<AudioApp[]>("list_audio_apps"),
  audioDevices: () => invoke<AudioDevice[]>("list_audio_devices"),
  /** Native file drag (Discord, Explorer, browser uploads …). */
  startDrag: (paths: string[]) => invoke<void>("start_drag", { paths }),
  async pickFolder(): Promise<string | null> {
    if (!isTauri()) return null;
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ directory: true, multiple: false });
    return typeof r === "string" ? r : null;
  },
  win: {
    minimize: () => window.__TAURI__?.window?.getCurrentWindow().minimize(),
    maximize: () => window.__TAURI__?.window?.getCurrentWindow().toggleMaximize(),
    hide: () => window.__TAURI__?.window?.getCurrentWindow().hide(),
  },
};
