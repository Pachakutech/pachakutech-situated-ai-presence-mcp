// Linux hosts that can run this daemon, and the JetPack line doctor prints.
// The command reads one text file. It does not open a Vulkan device and it
// does not dlopen an NVIDIA library.

import { readFileSync } from "node:fs";

const JETSON_ABSENT = "no /etc/nv_tegra_release; this arm64 machine is not reporting JetPack";

export const PRESENT_PATH_SENTENCE =
  "the present path fails with compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor) when that protocol is missing";

export const CAPTURE_LOG_SENTENCE =
  "the capture thread logs [overlay] capture thread started (dmabuf mode, gated by session activity) or the same sentence with SHM";

/** `linux` with `x64` or `arm64`. The note is the failure text. */
export function linuxDaemonCheck(platform: string, arch: string): { ok: boolean; note: string } {
  const ok = platform === "linux" && (arch === "x64" || arch === "arm64");
  return {
    ok,
    note: `found ${platform} ${arch}; the daemon runs on Linux x64 and Linux arm64`,
  };
}

/**
 * `firstLine` null means the file is absent. A string, including empty, means
 * the file was read. x64 with no file prints nothing.
 */
export function jetsonReleaseCheck(
  arch: string,
  firstLine: string | null,
): { ok: boolean; note: string } | null {
  if (firstLine !== null) return { ok: true, note: firstLine };
  if (arch === "arm64") return { ok: false, note: JETSON_ABSENT };
  return null;
}

/** The file's first line, or null when the path cannot be read. */
export function readTegraFirstLine(path: string): string | null {
  try {
    const text = readFileSync(path, "utf8");
    const end = text.indexOf("\n");
    const line = end < 0 ? text : text.slice(0, end);
    return line.endsWith("\r") ? line.slice(0, -1) : line;
  } catch {
    return null;
  }
}
