import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { bundledDaemonFile, getBundledDaemonPath } from "../src/daemonBinary.ts";
import {
  MAC_RITUALS,
  darwinDoctorRow,
  launchFor,
  packageFields,
  ritualReady,
  stagedDaemonRelative,
  type MacRitual,
} from "../src/macRitual.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const LINUX_ELF = "native/linux-x64/presence-daemon";

function recorded(arch: "arm64" | "x64", over: Partial<MacRitual> = {}): MacRitual {
  return {
    machine: "Andrew's Mac",
    platform: "darwin",
    arch,
    spawn: "disc came up",
    pointOrBreath: "breathed",
    speak: "system voice",
    retire: "disc left",
    ...over,
  };
}

test("M5.1 before the record a darwin doctor names the arch and does not start the linux elf", () => {
  for (const arch of ["arm64", "x64"] as const) {
    const launch = launchFor("darwin", arch, []);
    assert.equal(launch.action, "refuse");
    if (launch.action !== "refuse") continue;
    assert.match(launch.note, new RegExp(`found darwin ${arch}`));
    assert.match(launch.note, new RegExp(LINUX_ELF.replaceAll("/", "\\/")));
    assert.equal(launch.note.includes("native/darwin-"), false);
    const [label, ok, note] = darwinDoctorRow(arch, launch);
    assert.equal(label, `darwin ${arch}`);
    assert.equal(ok, false);
    assert.equal(note, launch.note);
  }
});

test("M5.2 a record names the machine, the arch, and the four steps, then that arch launches", () => {
  const arm = recorded("arm64");
  assert.equal(ritualReady(arm), true);
  assert.equal(arm.machine.includes("Mac"), true);
  const launch = launchFor("darwin", "arm64", [arm]);
  assert.deepEqual(launch, { action: "start", dir: "darwin-arm64" });
  const [label, ok, note] = darwinDoctorRow("arm64", launch);
  assert.equal(label, "darwin arm64");
  assert.equal(ok, true);
  assert.equal(note, "native/darwin-arm64/presence-daemon");

  const intel = launchFor("darwin", "x64", [arm]);
  assert.equal(intel.action, "refuse");
  const fields = packageFields([arm]);
  assert.deepEqual(fields.os, ["linux", "darwin"]);
  assert.deepEqual(fields.cpu, ["x64", "arm64"]);

  const onlyIntel = recorded("x64");
  assert.deepEqual(launchFor("darwin", "x64", [onlyIntel]), { action: "start", dir: "darwin-x64" });
  assert.equal(launchFor("darwin", "arm64", [onlyIntel]).action, "refuse");
  assert.deepEqual(packageFields([onlyIntel]), { os: ["linux", "darwin"], cpu: ["x64"] });

  const blankSpeak = recorded("arm64", { speak: "  " });
  assert.equal(ritualReady(blankSpeak), false);
  assert.equal(launchFor("darwin", "arm64", [blankSpeak]).action, "refuse");
  assert.deepEqual(packageFields([blankSpeak]), { os: ["linux"], cpu: ["x64"] });
});

test("M5.3 the linux x64 package still resolves the linux daemon", () => {
  const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8")) as { os: string[]; cpu: string[] };
  assert.deepEqual(MAC_RITUALS, []);
  assert.deepEqual(packageFields(MAC_RITUALS), { os: ["linux"], cpu: ["x64"] });
  assert.deepEqual(pkg.os, ["linux"]);
  assert.deepEqual(pkg.cpu, ["x64"]);

  assert.deepEqual(launchFor("linux", "x64", []), { action: "start", dir: "linux-x64" });
  assert.deepEqual(launchFor("linux", "x64", [recorded("arm64")]), { action: "start", dir: "linux-x64" });

  const path = getBundledDaemonPath();
  assert.equal(path, bundledDaemonFile("linux-x64"));
  assert.equal(path.endsWith(LINUX_ELF), true);
  assert.equal(stagedDaemonRelative("linux", "x64"), LINUX_ELF);
  assert.equal(stagedDaemonRelative("darwin", "arm64"), "native/darwin-arm64/presence-daemon");
  assert.equal(stagedDaemonRelative("darwin", "x64"), "native/darwin-x64/presence-daemon");
  assert.equal(stagedDaemonRelative("linux", "arm64"), null);
});
