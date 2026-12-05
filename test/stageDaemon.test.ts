import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { daemonDir } from "../src/daemonBinary.ts";
import {
  CAPTURE_LOG_SENTENCE,
  jetsonReleaseCheck,
  linuxDaemonCheck,
  PRESENT_PATH_SENTENCE,
  readTegraFirstLine,
} from "../src/hostPlatform.ts";
import { stagePaths } from "../scripts/stage-daemon.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

test("GJ1.1 daemonDir follows Node's arch", () => {
  assert.equal(daemonDir("arm64"), "linux-aarch64");
  assert.equal(daemonDir("x64"), "linux-x64");
  assert.equal(daemonDir("arm"), "linux-x64");
  assert.equal(daemonDir("arm64 "), "linux-x64");

  const src = readFileSync(join(root, "src/daemonBinary.ts"), "utf8");
  const start = src.indexOf("export function getBundledDaemonPath");
  const end = src.indexOf("if (!existsSync(path))");
  assert.ok(start >= 0 && end > start);
  const body = src.slice(start, end);
  assert.match(body, /daemonDir\(process\.arch\)/);
  assert.equal(body.includes("linux-x64"), false);
  assert.equal(body.includes("linux-aarch64"), false);
});

test("GJ1.2 stagePaths takes an explicit binary and arch", () => {
  const desktop = stagePaths({ arch: "x64", envArch: undefined, envBin: undefined });
  assert.equal(desktop.source, "daemon/target/release/presence-daemon");
  assert.equal(desktop.destination, "native/linux-x64/presence-daemon");

  const empty = stagePaths({ arch: "x64", envArch: "", envBin: "" });
  assert.deepEqual(empty, desktop);

  const cross = stagePaths({
    arch: "x64",
    envArch: "aarch64",
    envBin: "daemon/target/aarch64-unknown-linux-gnu/release/presence-daemon",
  });
  assert.equal(cross.source, "daemon/target/aarch64-unknown-linux-gnu/release/presence-daemon");
  assert.equal(cross.destination, "native/linux-aarch64/presence-daemon");

  const board = stagePaths({ arch: "arm64", envArch: undefined, envBin: undefined });
  assert.equal(board.source, "daemon/target/release/presence-daemon");
  assert.equal(board.destination, "native/linux-aarch64/presence-daemon");

  const forced = stagePaths({ arch: "arm64", envArch: "x64", envBin: "/tmp/presence-daemon" });
  assert.equal(forced.source, "/tmp/presence-daemon");
  assert.equal(forced.destination, "native/linux-x64/presence-daemon");

  const script = readFileSync(join(root, "scripts/stage-daemon.mjs"), "utf8");
  assert.equal(script.includes("speech/"), false);
  assert.match(script, /avatar_manifest\.json/);
});

test("GJ1.3 doctor accepts Linux arm64 and Linux x64", () => {
  assert.equal(linuxDaemonCheck("linux", "arm64").ok, true);
  assert.equal(linuxDaemonCheck("linux", "x64").ok, true);
  assert.equal(linuxDaemonCheck("linux", "arm").ok, false);
  assert.equal(linuxDaemonCheck("darwin", "arm64").ok, false);
  assert.equal(
    linuxDaemonCheck("darwin", "x64").note,
    "found darwin x64; the daemon runs on Linux x64 and Linux arm64",
  );
  assert.equal(
    linuxDaemonCheck("linux", "arm64").note,
    "found linux arm64; the daemon runs on Linux x64 and Linux arm64",
  );

  assert.equal(jetsonReleaseCheck("x64", null), null);
  assert.equal(jetsonReleaseCheck("arm", null), null);
  assert.deepEqual(jetsonReleaseCheck("arm64", null), {
    ok: false,
    note: "no /etc/nv_tegra_release; this arm64 machine is not reporting JetPack",
  });
  assert.deepEqual(jetsonReleaseCheck("x64", "# R36 (release), REVISION: 4.3"), {
    ok: true,
    note: "# R36 (release), REVISION: 4.3",
  });
  assert.deepEqual(jetsonReleaseCheck("arm64", "# R36 (release), REVISION: 4.3"), {
    ok: true,
    note: "# R36 (release), REVISION: 4.3",
  });

  const dir = mkdtempSync(join(tmpdir(), "gj1-tegra-"));
  try {
    const file = join(dir, "nv_tegra_release");
    writeFileSync(file, "# R36 (release), REVISION: 4.3\nmore\n");
    assert.equal(readTegraFirstLine(file), "# R36 (release), REVISION: 4.3");
    writeFileSync(file, "# R35\r\n");
    assert.equal(readTegraFirstLine(file), "# R35");
    assert.equal(readTegraFirstLine(join(dir, "missing")), null);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }

  assert.equal(
    PRESENT_PATH_SENTENCE,
    "the present path fails with compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor) when that protocol is missing",
  );
  assert.equal(
    CAPTURE_LOG_SENTENCE,
    "the capture thread logs [overlay] capture thread started (dmabuf mode, gated by session activity) or the same sentence with SHM",
  );

  const cli = readFileSync(join(root, "src/cli.ts"), "utf8");
  const start = cli.indexOf("async function doctor()");
  const end = cli.indexOf("\nfunction finite(");
  const body = cli.slice(start, end);
  assert.match(body, /Linux x64 or arm64/);
  assert.match(body, /linuxDaemonCheck\(process\.platform, process\.arch\)/);
  assert.match(body, /readTegraFirstLine\("\/etc\/nv_tegra_release"\)/);
  assert.match(body, /PRESENT_PATH_SENTENCE/);
  assert.match(body, /CAPTURE_LOG_SENTENCE/);
  assert.equal(body.includes("dlopen"), false);
  assert.equal(body.includes("libnvinfer"), false);
  assert.equal(body.includes("libcudart"), false);
  assert.equal(body.includes("vkCreateDevice"), false);

  const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  assert.deepEqual(pkg.cpu, ["x64"]);
  assert.equal(pkg.scripts["build:daemon"].includes("--target"), false);

  const readme = readFileSync(join(root, "daemon/README.md"), "utf8");
  const build = readme.indexOf("## Build");
  const heading = readme.indexOf("### aarch64");
  assert.ok(build >= 0 && heading > build);
  assert.match(readme, /--target aarch64-unknown-linux-gnu/);
  assert.match(readme, /PRESENCE_DAEMON_ARCH=aarch64/);
  assert.match(readme, /PRESENCE_DAEMON_BIN=daemon\/target\/aarch64-unknown-linux-gnu\/release\/presence-daemon/);
});
