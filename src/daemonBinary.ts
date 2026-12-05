// Resolves the prebuilt daemon that ships inside this npm package.
// dist/daemonBinary.js -> ../native/<daemonDir(process.arch)>/presence-daemon
// Never a Cargo target path: consumers do not have a Rust build tree.
// The other directory is not a fallback. A missing arm64 binary is an error.

import { accessSync, constants, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));

/** `arm64` is the Jetson tree. Every other Node arch is the desktop tree. */
export function daemonDir(arch: string): string {
  return arch === "arm64" ? "linux-aarch64" : "linux-x64";
}

export function getBundledDaemonPath(): string {
  const path = join(here, "..", "native", daemonDir(process.arch), "presence-daemon");

  if (!existsSync(path)) {
    throw new Error(
      [
        "Bundled presence-daemon was not found.",
        `Expected: ${path}`,
        "Reinstall @pachakutech/presence-mcp, or from a git checkout run: npm run prepare:package",
      ].join("\n"),
    );
  }

  try {
    accessSync(path, constants.X_OK);
  } catch {
    throw new Error(
      [
        "Bundled presence-daemon is not executable.",
        `Expected mode 0755: ${path}`,
        "Reinstall @pachakutech/presence-mcp.",
      ].join("\n"),
    );
  }

  return path;
}
