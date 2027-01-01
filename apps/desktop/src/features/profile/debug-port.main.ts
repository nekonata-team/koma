import { app } from "electron";
import { readFileSync } from "node:fs";
import { join } from "node:path";

export function remoteDebuggingPort(): number | null {
  const raw = app.commandLine.getSwitchValue("remote-debugging-port");
  const port = Number.parseInt(raw, 10);
  if (Number.isFinite(port) && port > 0) return port;
  try {
    const firstLine = readFileSync(join(app.getPath("userData"), "DevToolsActivePort"), "utf8")
      .split(/\r?\n/, 1)[0]
      ?.trim();
    const activePort = Number.parseInt(firstLine ?? "", 10);
    return Number.isFinite(activePort) && activePort > 0 ? activePort : null;
  } catch {
    return null;
  }
}
