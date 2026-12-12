import { describe, expect, it } from "vitest";
import { isNewerVersion } from "./update";

describe("GitHub release version comparison", () => {
  it("offers newer stable releases only", () => {
    expect(isNewerVersion("v2.4.2", "2.4.1")).toBe(true);
    expect(isNewerVersion("v2.5.0", "2.4.9")).toBe(true);
    expect(isNewerVersion("v2.4.1", "2.4.1")).toBe(false);
    expect(isNewerVersion("v2.4.0", "2.4.1")).toBe(false);
    expect(isNewerVersion("v2.5.0-beta.1", "2.4.1")).toBe(false);
    expect(isNewerVersion("garbage", "2.4.1")).toBe(false);
  });
});
