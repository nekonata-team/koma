import { app, type Session } from "electron";

export function monitorProcesses(browsing: Session): void {
  app.on("web-contents-created", (_, contents) => {
    const target = contents.session === browsing ? "web" : "ui";
    const id = contents.id;
    // After a crash getOSProcessId() may no longer identify the failed renderer.
    let pid = contents.getOSProcessId();
    contents.on("did-navigate", () => {
      pid = contents.getOSProcessId();
    });
    contents.on("render-process-gone", (_event, { reason, exitCode }) => {
      console.error("[koma:renderer-gone]", new Date().toISOString(), {
        target,
        id,
        pid,
        reason,
        exitCode,
      });
    });
  });
  app.on("child-process-gone", (_, { type, reason, exitCode }) => {
    console.error("[koma:child-gone]", new Date().toISOString(), { type, reason, exitCode });
  });

  const timer = setInterval(() => {
    const usage = app.getAppMetrics().map(({ type, pid, memory }) => {
      const mib = Math.round(memory.workingSetSize / 1024);
      return `${type}:${pid}=${mib}MiB`;
    });
    console.error("[koma:memory]", new Date().toISOString(), usage.join(" "));
  }, 60_000);
  app.once("will-quit", () => clearInterval(timer));
}
