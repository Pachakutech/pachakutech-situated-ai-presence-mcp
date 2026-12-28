// Copies the release presence-daemon into native/<platform>-<arch>/.
// Linux stays native/linux-x64. A darwin Node stages native/darwin-arm64
// or native/darwin-x64. Publish-time only: prepublishOnly runs this,
// npm install does not. prepare:package builds dist before this script.
import { chmod, copyFile, mkdir, rm, stat } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { stagedDaemonRelative } from "../dist/macRitual.js";

const source = resolve("daemon/target/release/presence-daemon");

function destinationRelative() {
  const platform = process.env.PRESENCE_STAGE_PLATFORM ?? process.platform;
  const arch = process.env.PRESENCE_STAGE_ARCH ?? process.arch;
  if (platform === "darwin") {
    const relative = stagedDaemonRelative(platform, arch);
    if (relative === null) {
      throw new Error(`No stage directory for ${platform} ${arch}.`);
    }
    return relative;
  }
  return "native/linux-x64/presence-daemon";
}

const destination = resolve(destinationRelative());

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
