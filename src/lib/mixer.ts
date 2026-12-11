import { useEffect, useRef, useState } from "react";
import { api } from "./bridge";
import type { ClipTrack } from "./types";

export interface MixTrack extends ClipTrack {
  /** 0-200 % */
  volume: number;
  muted: boolean;
  solo: boolean;
}

/** Effective linear gain of a track given the whole mix (solo wins). */
export function effectiveGain(t: MixTrack, all: MixTrack[]): number {
  const anySolo = all.some((x) => x.solo);
  if (t.muted || (anySolo && !t.solo)) return 0;
  return t.volume / 100;
}

/**
 * Plays every audio track of a clip through its own gain node, locked to the
 * `<video>` element (which itself is muted while the mixer is active).
 */
export function useTrackMixer(video: React.RefObject<HTMLVideoElement | null>, path: string, hasAudio: boolean) {
  const [tracks, setTracks] = useState<MixTrack[]>([]);
  const [state, setState] = useState<"idle" | "loading" | "ready" | "error">("idle");
  const ctx = useRef<AudioContext | null>(null);
  const buffers = useRef<AudioBuffer[]>([]);
  const gains = useRef<GainNode[]>([]);
  const sources = useRef<AudioBufferSourceNode[]>([]);

  // Load + decode every track.
  useEffect(() => {
    let cancelled = false;
    setTracks([]);
    buffers.current = [];
    gains.current = [];
    if (!hasAudio) {
      setState("idle");
      return;
    }
    setState("loading");
    (async () => {
      const list = await api.clipTracks(path);
      if (cancelled) return;
      const ac = ctx.current ?? new AudioContext({ sampleRate: 48000 });
      ctx.current = ac;
      const decoded = await Promise.all(
        list.map(async (t) => ac.decodeAudioData(await api.clipTrackAudio(path, t.index))),
      );
      if (cancelled) return;
      buffers.current = decoded;
      gains.current = decoded.map(() => {
        const g = ac.createGain();
        g.connect(ac.destination);
        return g;
      });
      setTracks(list.map((t) => ({ ...t, volume: 100, muted: false, solo: false })));
      setState("ready");
    })().catch((e) => {
      console.warn("[mixer]", e);
      if (!cancelled) setState("error");
    });
    return () => {
      cancelled = true;
    };
  }, [path, hasAudio]);

  // Live gains.
  useEffect(() => {
    tracks.forEach((t, i) => {
      const g = gains.current[i];
      if (g && ctx.current) g.gain.setTargetAtTime(effectiveGain(t, tracks), ctx.current.currentTime, 0.015);
    });
  }, [tracks]);

  // Transport sync with the <video>.
  useEffect(() => {
    const v = video.current;
    const ac = ctx.current;
    if (!v || !ac || state !== "ready") return;
    v.muted = true;
    const stop = () => {
      sources.current.forEach((s) => {
        try {
          s.stop();
        } catch {
          /* already stopped */
        }
        s.disconnect();
      });
      sources.current = [];
    };
    const start = () => {
      stop();
      if (v.paused || v.ended) return;
      void ac.resume();
      sources.current = buffers.current.map((buf, i) => {
        const s = ac.createBufferSource();
        s.buffer = buf;
        s.playbackRate.value = v.playbackRate;
        s.connect(gains.current[i]);
        const at = v.currentTime;
        if (at < buf.duration) s.start(0, at);
        return s;
      });
    };
    const events: [string, () => void][] = [
      ["play", start],
      ["playing", start],
      ["seeked", start],
      ["ratechange", start],
      ["pause", stop],
      ["seeking", stop],
      ["waiting", stop],
      ["ended", stop],
    ];
    events.forEach(([e, f]) => v.addEventListener(e, f));
    start();
    return () => {
      events.forEach(([e, f]) => v.removeEventListener(e, f));
      stop();
      v.muted = false;
    };
  }, [video, state, path]);

  useEffect(
    () => () => {
      void ctx.current?.close();
      ctx.current = null;
    },
    [],
  );

  const set = (i: number, p: Partial<MixTrack>) =>
    setTracks((all) => all.map((t, j) => (j === i ? { ...t, ...p } : t)));
  const reset = () => setTracks((all) => all.map((t) => ({ ...t, volume: 100, muted: false, solo: false })));
  const gainsFor = () => tracks.map((t) => effectiveGain(t, tracks));
  const dirty = tracks.some((t) => t.volume !== 100 || t.muted || t.solo);

  return { tracks, state, set, reset, gainsFor, dirty };
}

/** Starts a native drag once the pointer moved a few pixels while pressed. */
export function dragOut(paths: () => string[], onError?: (error: unknown) => void) {
  return (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const x0 = e.clientX;
    const y0 = e.clientY;
    const move = (ev: PointerEvent) => {
      if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 6) return;
      ev.preventDefault();
      cleanup();
      void api.startDrag(paths()).catch((error) => onError?.(error));
    };
    const cleanup = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", cleanup);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", cleanup);
  };
}
