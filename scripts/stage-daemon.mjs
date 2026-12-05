// Copies a release presence-daemon into native/linux-x64/ or
// native/linux-aarch64/. Publish-time only: prepublishOnly runs this,
// npm install does not. Speech binaries are not part of this copy.
import { realpathSync } from "node:fs";
import { chmod, copyFile, mkdir, rm, stat } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HOST_BIN = "daemon/target/release/presence-daemon";

/**
 * Pure path choice. `envBin` is PRESENCE_DAEMON_BIN. `envArch` is
 * PRESENCE_DAEMON_ARCH, and only `x64` or `aarch64` name a tree.
 * Anything else follows Node's `arch`: arm64 stages aarch64, else x64.
 */
export function stagePaths({ arch, envArch, envBin }) {
  const selected = envArch === "x64" || envArch === "aarch64" ? envArch : arch === "arm64" ? "aarch64" : "x64";
  return {
    source: envBin ? envBin : HOST_BIN,
    destination: `native/linux-${selected}/presence-daemon`,
  };
}

function invokedDirectly() {
  const arg = process.argv[1];
  if (!arg) return false;
  try {
    return realpathSync(arg) === realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
}

async function stage() {
  const picked = stagePaths({
    arch: process.arch,
    envArch: process.env.PRESENCE_DAEMON_ARCH,
    envBin: process.env.PRESENCE_DAEMON_BIN,
  });
  const source = resolve(picked.source);
  const destination = resolve(picked.destination);

  try {
    const sourceStat = await stat(source);
    if (!sourceStat.isFile()) {
      throw new Error(`${source} is not a file`);
    }
  } catch (error) {
    if (error && typeof error === "object" && "code" in error && error.code === "ENOENT") {
      throw new Error(
        `Daemon binary not found at ${source}. Run npm run build:daemon first.`,
      );
    }
    throw error;
  }

  await mkdir(dirname(destination), { recursive: true });
  // An empty directory was created at this path while sketching the layout.
  // copyFile cannot replace a directory.
  await rm(destination, { recursive: true, force: true });
  await copyFile(source, destination);
  await chmod(destination, 0o755);

  console.error(`Staged daemon: ${destination}`);

  // Package payload, copied from assets/ at stage time. A binary built in this
  // checkout reads assets/ directly. This directory is what an install uses
  // once that checkout path is gone (daemon/src/main.rs: avatar_manifest).
  const assetNames = ["avatar_manifest.json", "humanoid_proxy_rigged.glb", "humanoid_proxy_rigged.splatbind"];
  const assetDir = resolve(dirname(destination), "assets");
  await mkdir(assetDir, { recursive: true });
  for (const name of assetNames) {
    await copyFile(resolve("assets", name), resolve(assetDir, name));
  }
  console.error(`Staged avatar assets: ${assetDir}`);
}

if (invokedDirectly()) {
  await stage();
}
