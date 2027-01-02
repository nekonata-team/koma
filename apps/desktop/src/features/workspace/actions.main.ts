import {
  type DesktopCommandRequest,
  type DesktopCommandResult,
  type DesktopWorkspaceSnapshot,
} from "../../platform/contract.js";

export interface WorkspaceActions {
  workspace: () => DesktopWorkspaceSnapshot;
  workspaceIsActive: () => boolean;
  executeWorkspaceCommand: (
    request: DesktopCommandRequest,
    source?: "main" | "renderer",
  ) => DesktopCommandResult;
  sendToast: (message: string, notificationId?: string) => void;
}

export function toastCommandResult(
  { sendToast }: Pick<WorkspaceActions, "sendToast">,
  result: DesktopCommandResult,
): DesktopCommandResult {
  if (result.status === "error") sendToast(result.error);
  else if (result.toast) sendToast(result.toast);
  return result;
}

export function runIfKomaExists({ workspaceIsActive }: WorkspaceActions, fn: () => void): void {
  if (!workspaceIsActive()) return;
  try {
    fn();
  } catch (err: unknown) {
    if (err instanceof Error && err.message.startsWith("Koma not found:")) return;
    throw err;
  }
}
