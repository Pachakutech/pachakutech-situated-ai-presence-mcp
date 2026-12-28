// The Mac publish gate. Empty until a machine records spawn, a point or a
// breath, a speak, and a retire. Doctor on darwin refuses the Linux ELF
// while this list has no row for that arch.

export type MacArch = "arm64" | "x64";

export type MacRitual = {
  machine: string;
  platform: "darwin";
  arch: MacArch;
  spawn: string;
  pointOrBreath: string;
  speak: string;
  retire: string;
};

/** Shipped record. A row is added only after that Mac has done the four steps. */
export const MAC_RITUALS: readonly MacRitual[] = [];

export type DaemonDir = "linux-x64" | "darwin-arm64" | "darwin-x64";

export type Launch =
  | { action: "start"; dir: DaemonDir }
  | { action: "refuse"; note: string };

const LINUX_ELF = "native/linux-x64/presence-daemon";

export function ritualReady(row: MacRitual): boolean {
  if (row.platform !== "darwin") return false;
  if (row.arch !== "arm64" && row.arch !== "x64") return false;
  if (row.machine.trim() === "") return false;
  return [row.spawn, row.pointOrBreath, row.speak, row.retire].every((step) => step.trim() !== "");
}

export function launchFor(platform: string, arch: string, rituals: readonly MacRitual[]): Launch {
  if (platform === "darwin" && (arch === "arm64" || arch === "x64")) {
    const ready = rituals.some((row) => ritualReady(row) && row.arch === arch);
    if (!ready) {
      return {
        action: "refuse",
        note: `found darwin ${arch}; ${LINUX_ELF} was not started. Next is docs/plans/migration_to_mobile_and_mac.md`,
      };
    }
    return { action: "start", dir: arch === "arm64" ? "darwin-arm64" : "darwin-x64" };
  }
  return { action: "start", dir: "linux-x64" };
}

/** Doctor row for a darwin host. The label names the platform and the arch. */
export function darwinDoctorRow(arch: string, launch: Launch): [string, boolean, string] {
  const label = `darwin ${arch}`;
  if (launch.action === "start" && (launch.dir === "darwin-arm64" || launch.dir === "darwin-x64")) {
    return [label, true, `native/${launch.dir}/presence-daemon`];
  }
  const note =
    launch.action === "refuse"
      ? launch.note
      : `found darwin ${arch}; ${LINUX_ELF} was not started. Next is docs/plans/migration_to_mobile_and_mac.md`;
  return [label, false, note];
}

/** npm os/cpu after the records that are actually filled. x64 stays for Linux. */
export function packageFields(rituals: readonly MacRitual[]): { os: string[]; cpu: string[] } {
  const arches = new Set<MacArch>();
  for (const row of rituals) {
    if (ritualReady(row)) arches.add(row.arch);
  }
  const os = arches.size > 0 ? ["linux", "darwin"] : ["linux"];
  const cpu = ["x64"];
  if (arches.has("arm64")) cpu.push("arm64");
  return { os, cpu };
}

/** Relative path the stager copies into. Null for a pair this ticket does not stage. */
export function stagedDaemonRelative(platform: string, arch: string): string | null {
  if (platform === "linux" && arch === "x64") return "native/linux-x64/presence-daemon";
  if (platform === "darwin" && arch === "arm64") return "native/darwin-arm64/presence-daemon";
  if (platform === "darwin" && arch === "x64") return "native/darwin-x64/presence-daemon";
  return null;
}
