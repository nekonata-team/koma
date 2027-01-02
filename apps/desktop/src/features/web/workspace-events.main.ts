import { toastCommandResult, type WorkspaceActions } from "../workspace/actions.main.js";
import { type WebContents, type BrowserWindow } from "electron";
import type { WebKomaRegistryOptions } from "./web-koma-registry.main.js";
import type { WebNavEvent, WebNavUiActionKind } from "./web-bridges.main.js";
import { DESKTOP_IPC_CHANNEL } from "../../platform/contract.js";

export function webWorkspaceEvents(
  win: BrowserWindow,
  ui: WebContents,
  { workspace, workspaceIsActive, executeWorkspaceCommand, sendToast }: WorkspaceActions,
): Pick<
  WebKomaRegistryOptions,
  | "onCreateChildKoma"
  | "onCreateDevToolsKoma"
  | "onNotification"
  | "onToast"
  | "onExecuteCommand"
  | "onWebNavUiAction"
> {
  let lastWebToast = -Infinity;
  return {
    onCreateChildKoma: (openerKomaId, url, foreground) => {
      const result = executeWorkspaceCommand({
        op: "create-koma",
        kind: "web",
        target: url,
        komaId: openerKomaId,
        focus: foreground,
      });
      if (result.status !== "ok" || !result.createdKomaId) {
        throw new Error(result.status === "error" ? result.error : "Missing child Koma ID");
      }
      return result.createdKomaId;
    },
    onCreateDevToolsKoma: (targetKomaId, label) => {
      const result = executeWorkspaceCommand({
        op: "create-koma",
        kind: "web",
        target: "about:blank",
        label,
        komaId: targetKomaId,
        focus: true,
      });
      if (result.status !== "ok" || !result.createdKomaId) {
        throw new Error(result.status === "error" ? result.error : "Missing DevTools Koma ID");
      }
      return result.createdKomaId;
    },
    onNotification: (komaId, title, body) => {
      if (!workspaceIsActive()) return;
      const { snapshot } = executeWorkspaceCommand({
        op: "push-notification",
        komaId,
        label: title,
        target: body,
      });
      const note = snapshot.notifications.at(-1);
      if (note && win.isFocused() && performance.now() - lastWebToast >= 4000) {
        lastWebToast = performance.now();
        sendToast([note.sourceContext, note.title, note.body].filter(Boolean).join(" — "), note.id);
      }
    },
    onToast: sendToast,
    onExecuteCommand: (req) => {
      if (!workspaceIsActive()) return;
      try {
        toastCommandResult({ sendToast }, executeWorkspaceCommand(req));
      } catch (err: unknown) {
        sendToast(err instanceof Error ? err.message : String(err));
      }
    },
    onWebNavUiAction: (action: WebNavUiActionKind, event: WebNavEvent) => {
      switch (action) {
        case "open-palette":
          if (!ui.isDestroyed()) ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
          return;
        case "edit-url":
          if (!ui.isDestroyed()) {
            ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "edit-focused-url");
          }
          return;
        case "open-url":
          if (!ui.isDestroyed()) {
            ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "open-focused-url");
          }
          return;
        case "open-current-page-in-new-koma":
          if (!ui.isDestroyed()) {
            ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "open-url-in-new-koma");
          }
          return;
        case "focus-first-koma": {
          const snap = workspace();
          const first = snap.sheets[snap.activeSheetIndex]?.komas[0];
          if (first) executeWorkspaceCommand({ op: "focus-koma", komaId: first.id });
          return;
        }
        case "focus-last-koma": {
          const snap = workspace();
          const komas = snap.sheets[snap.activeSheetIndex]?.komas ?? [];
          const last = komas[komas.length - 1];
          if (last) executeWorkspaceCommand({ op: "focus-koma", komaId: last.id });
          return;
        }
        case "copy-sheet-id":
          toastCommandResult(
            { sendToast },
            executeWorkspaceCommand({ op: "copy-current-sheet-id" }),
          );
          return;
        case "keep-in-drawer":
          if (event.url) {
            const snap = workspace();
            const prevFocusedId = snap.sheets[snap.activeSheetIndex]?.focusedKomaId ?? undefined;
            const created = executeWorkspaceCommand({
              op: "create-koma",
              kind: "web",
              target: event.url,
              komaId: event.komaId,
              focus: true,
            });
            if (created.status === "ok" && created.createdKomaId) {
              executeWorkspaceCommand({ op: "stow-focused-to-drawer" });
              if (prevFocusedId && prevFocusedId !== created.createdKomaId) {
                executeWorkspaceCommand({
                  op: "focus-koma",
                  komaId: prevFocusedId,
                  reveal: false,
                });
              }
            }
          }
          return;
      }
    },
  };
}
