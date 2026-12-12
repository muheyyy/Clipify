const RELEASE_API = "https://api.github.com/repos/muheyyy/Clipify/releases/latest";

export type UpdateState =
  | { status: "checking" }
  | { status: "current" }
  | { status: "available"; version: string }
  | { status: "error"; message: string };

function versionParts(value: string): number[] | null {
  const match = /^v?(\d+)\.(\d+)\.(\d+)$/.exec(value.trim());
  return match ? match.slice(1).map(Number) : null;
}

export function isNewerVersion(candidate: string, installed: string): boolean {
  const next = versionParts(candidate);
  const current = versionParts(installed);
  if (!next || !current) return false;
  for (let i = 0; i < 3; i++) {
    if (next[i] !== current[i]) return next[i] > current[i];
  }
  return false;
}

export async function checkGitHubRelease(installed: string): Promise<UpdateState> {
  const controller = new AbortController();
  const timeout = window.setTimeout(() => controller.abort(), 8_000);
  try {
    const response = await fetch(RELEASE_API, {
      headers: { Accept: "application/vnd.github+json" },
      signal: controller.signal,
      cache: "no-store",
    });
    if (!response.ok) throw new Error(`GitHub returned HTTP ${response.status}`);
    const release: unknown = await response.json();
    if (!release || typeof release !== "object" || !("tag_name" in release) || typeof release.tag_name !== "string") {
      throw new Error("GitHub returned an invalid release");
    }
    return isNewerVersion(release.tag_name, installed)
      ? { status: "available", version: release.tag_name.replace(/^v/, "") }
      : { status: "current" };
  } catch (error) {
    return { status: "error", message: String(error) };
  } finally {
    window.clearTimeout(timeout);
  }
}
