import { describe, expect, it } from "vitest";
import { canSaveClip, captureLabel } from "./captureStatus";
import type { EngineStats } from "./types";

const stats = (state: EngineStats["state"], ring_frames = 10) => ({ state, ring_frames, buffered_seconds: 12.4 } as EngineStats);

describe("capture status", () => {
  it("treats buffering as active recording", () => {
    expect(captureLabel(stats("buffering"), true)).toBe("Recording · 12s");
    expect(canSaveClip(stats("buffering"))).toBe(true);
  });
  it("waits for frames and reconnects after display loss", () => {
    expect(canSaveClip(stats("buffering", 0))).toBe(false);
    expect(captureLabel(stats("recovering"), true)).toBe("Reconnecting display…");
    expect(canSaveClip(stats("recovering"))).toBe(false);
  });
});
