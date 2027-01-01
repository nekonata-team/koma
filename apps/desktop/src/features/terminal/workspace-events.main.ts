import { runIfKomaExists, type WorkspaceActions } from "../workspace/actions.main.js";
import type { TerminalEventSink } from "./terminal-manager.main.js";

export function terminalWorkspaceEvents(actions: WorkspaceActions): TerminalEventSink {
  const { workspace, workspaceIsActive, executeWorkspaceCommand, sendToast } = actions;
  return {
    onTitleChanged: (komaId, title) => {
      if (!workspaceIsActive()) return;
      executeWorkspaceCommand({ op: "update-terminal-title", komaId, label: title });
    },
    onPwdChanged: (komaId, cwd) => {
      if (!workspaceIsActive()) return;
      executeWorkspaceCommand({ op: "update-terminal-cwd", komaId, target: cwd });
    },
    onExited: (komaId) => {
      runIfKomaExists(actions, () => {
        executeWorkspaceCommand({ op: "close-koma", komaId });
      });
    },
    onBell: (komaId) => {
      if (!workspaceIsActive()) return;
      executeWorkspaceCommand({
        op: "push-notification",
        komaId,
        label: "Terminal Bell",
        target: "Attention requested",
      });
      sendToast("Terminal Bell — Attention requested");
    },
    onPromptStarted: (komaId) => {
      if (!workspaceIsActive()) return;
      if (workspace().statuses.some((s) => s.komaId === komaId)) {
        executeWorkspaceCommand({ op: "clear-active-status", komaId });
      }
    },
    onPromptSubmitted: (komaId) => {
      if (!workspaceIsActive()) return;
      if (
        workspace().statuses.some(
          (s) => s.komaId === komaId && (s.state === "done" || s.state === "error"),
        )
      ) {
        executeWorkspaceCommand({ op: "clear-completed-status", komaId });
      }
    },
    onNotification: (komaId, title, body) => {
      if (!workspaceIsActive()) return;
      executeWorkspaceCommand({
        op: "push-notification",
        komaId,
        label: title,
        target: body,
      });
      const summary = title && body ? `${title} — ${body}` : title || body;
      if (summary) sendToast(summary);
    },
    onProgramStatus: (komaId, status) => {
      if (!workspaceIsActive()) return;
      executeWorkspaceCommand({
        op: "apply-program-status",
        komaId,
        statusId: status.id,
        statusState: status.state,
        statusKind: status.kind,
        statusProgress: status.progress,
        statusApp: status.app,
        statusTitle: status.title,
        statusMessage: status.message,
      });
    },
  };
}
