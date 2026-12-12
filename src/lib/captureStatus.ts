import type { EngineStats } from "./types";

export function captureLabel(stats: EngineStats | null, en: boolean): string {
  switch (stats?.state) {
    case "recovering": return en ? "Reconnecting display…" : "Bildschirm wird neu verbunden…";
    case "starting": return en ? "Starting capture…" : "Aufnahme startet…";
    case "buffering":
    case "flushing": return `${en ? "Recording" : "Aufnahme läuft"} · ${Math.round(stats.buffered_seconds)}s`;
    default: return en ? "Capture paused" : "Aufnahme pausiert";
  }
}

export function canSaveClip(stats: EngineStats | null): boolean {
  return !!stats && (stats.state === "buffering" || stats.state === "flushing") && stats.ring_frames > 0;
}
