// Path of the stage socket, when PRESENCE_STAGE selects it.
// Doctor prints the path. It does not connect.

export function stageSocketPath(env: { [key: string]: string | undefined }): string | null {
  const choice = env.PRESENCE_STAGE;
  if (choice !== "1" && choice !== "json") return null;
  const over = env.PRESENCE_STAGE_SOCKET;
  if (over) return over;
  const presence =
    env.PRESENCE_DAEMON_SOCKET || `${env.XDG_RUNTIME_DIR || "/tmp"}/pachakutech/presence.sock`;
  const slash = presence.lastIndexOf("/");
  const dir = slash >= 0 ? presence.slice(0, slash) : ".";
  return `${dir}/stage.sock`;
}
