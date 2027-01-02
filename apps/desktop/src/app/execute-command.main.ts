import type { DesktopIpcRuntime } from "../features/profile/desktop-ipc-runtime.main.js";
import { usableWidth } from "../features/sheet/layout.shared.js";
import {
  executeHostAction,
  type HostActionContext,
} from "../features/workspace/host-actions.main.js";
import {
  isHostAction,
  toNativeCommandRequest,
  type DesktopCommandRequest,
  type DesktopCommandResult,
  type DesktopConfigSnapshot,
  type SurfaceBounds,
} from "../platform/contract.js";

export function createCommandExecutor({
  sessionId,
  native,
  terminalNative,
  webRegistry,
  reconciler,
  getDefaultBounds,
  applyConfig,
  launchTerminal,
}: Omit<HostActionContext, "executeCommand"> & {
  getDefaultBounds: () => SurfaceBounds;
  applyConfig: (config: DesktopConfigSnapshot) => void;
  launchTerminal: DesktopIpcRuntime["launchTerminal"];
}) {
  const workspace = () => native.getDesktopWorkspace(sessionId);
  function executeWorkspaceCommand(
    req: DesktopCommandRequest,
    source: "main" | "renderer" = "main",
  ): DesktopCommandResult {
    if (isHostAction(req)) {
      return executeHostAction(
        {
          sessionId,
          native,
          terminalNative,
          webRegistry,
          reconciler,
          executeCommand: executeWorkspaceCommand,
        },
        req,
        source,
      );
    }

    if (req.op === "close-koma" || req.op === "close-focused-koma") {
      const snapshot = workspace();
      const id =
        req.op === "close-koma"
          ? req.komaId
          : snapshot.sheets[snapshot.activeSheetIndex]?.focusedKomaId;
      if (id && webRegistry.requestClose(id, req.preferLeft)) {
        return { status: "ok", snapshot, terminalLaunches: [] };
      }
    }
    const nativeReq =
      req.op === "resize-focused-koma"
        ? toNativeCommandRequest(
            req,
            usableWidth(getDefaultBounds().width, workspace().config.defaultGap),
          )
        : toNativeCommandRequest(req);
    const result = native.executeDesktopCommand(sessionId, nativeReq);
    let revealFocused = false;
    if (result.status === "ok") {
      if (req.op === "reload-config") applyConfig(result.snapshot.config);
      for (const launch of result.terminalLaunches) launchTerminal(launch);
      revealFocused =
        req.op === "focus-koma"
          ? req.reveal !== false
          : req.op !== "set-koma-width" &&
            req.op !== "set-input-mode" &&
            req.op !== "update-terminal-cwd" &&
            req.op !== "update-terminal-title" &&
            req.op !== "clear-active-status" &&
            req.op !== "clear-completed-status";
    }
    if (source === "renderer") reconciler.sync(result.snapshot, true, revealFocused);
    else reconciler.scheduleChange(revealFocused);
    return result;
  }

  return executeWorkspaceCommand;
}
