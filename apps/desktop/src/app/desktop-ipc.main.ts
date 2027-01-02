import type { WorkspaceActions } from "../features/workspace/actions.main.js";
import { ipcMain, type IpcMainInvokeEvent, type BrowserWindow } from "electron";
import type { OverviewCaptureCoordinator } from "../features/overview/capture-coordinator.main.js";
import type { SheetStack } from "../features/sheet/sheet-stack.main.js";
import type { TerminalManager } from "../features/terminal/terminal-manager.main.js";
import type { WebKomaRegistry } from "../features/web/web-koma-registry.main.js";
import { buildWebHeaderMenu } from "../features/web/web-header-menu.main.js";
import { executeSheetClose } from "../features/workspace/lifecycle.main.js";
import { screenshotFocusedKoma } from "../features/workspace/screenshot.main.js";
import type { WorkspaceReconciler } from "../features/workspace/reconciler.main.js";
import { createDesktopIpcHandler } from "../platform/ipc-handler.js";
import { overlayUiUrl, stripUiUrl } from "../platform/paths.js";
import { isValidKomaId } from "../shared/ids.js";
import {
  DESKTOP_IPC_CHANNEL,
  type KomaId,
  isTrustedIpcSender,
  type DesktopConfigSnapshot,
  type NativeDesktopBridge,
} from "../platform/contract.js";

interface DesktopIpcOptions {
  win: BrowserWindow;
  stack: SheetStack;
  native: NativeDesktopBridge;
  sessionId: string;
  overview: OverviewCaptureCoordinator;
  terminals: TerminalManager;
  webRegistry: WebKomaRegistry;
  reconciler: WorkspaceReconciler;
  captureView: (id: KomaId, kind?: "web" | "terminal") => Promise<Electron.NativeImage | null>;
  getShortcuts: () => DesktopConfigSnapshot["workspaceShortcuts"];
}

export function attachDesktopIpc(
  {
    win,
    stack,
    native,
    sessionId,
    overview,
    terminals,
    webRegistry,
    reconciler,
    captureView,
    getShortcuts,
  }: DesktopIpcOptions,
  { workspace, workspaceIsActive, executeWorkspaceCommand, sendToast }: WorkspaceActions,
) {
  const ui = stack.overlay.webContents;
  const expectedStripUrl = stripUiUrl();
  const expectedUiUrl = overlayUiUrl();
  const stripSender = (event: IpcMainInvokeEvent | Electron.IpcMainEvent) =>
    isTrustedIpcSender(event, stack.active.strip.webContents, expectedStripUrl);
  const handler = createDesktopIpcHandler({
    mainWebContents: ui,
    failedWebUrls: webRegistry.failedWebUrls,
    expectedUiUrl,
    expectedStripUrl,
    native,
    sessionId,
    overview,
    executeCommand: async (req) => {
      if (req.op === "close-sheet") {
        return executeSheetClose(req, {
          workspace,
          confirmBeforeUnload: (ids) => webRegistry.confirmBeforeUnload(ids),
          isActive: workspaceIsActive,
          execute: () => executeWorkspaceCommand(req, "renderer"),
        });
      }
      if (req.op !== "screenshot-focused-koma" && req.op !== "copy-focused-koma-screenshot")
        return executeWorkspaceCommand(req, "renderer");
      const snapshot = workspace();
      const toast = await screenshotFocusedKoma(
        win,
        snapshot,
        captureView,
        req.op === "copy-focused-koma-screenshot",
      );
      if (!workspaceIsActive()) return { status: "ok", snapshot, terminalLaunches: [] };
      return {
        status: "ok",
        snapshot: workspace(),
        terminalLaunches: [],
        ...(toast && { toast }),
      };
    },
    onTerminalSurface: (komaId, action) => terminals.surfaceAction(komaId, action),
    activeStrip: () => stack.active.strip.webContents,
    allStrips: () => stack.layers.map((layer) => layer.strip.webContents),
    executeStripCommand: (req) => {
      const result = executeWorkspaceCommand(req);
      if (result.status === "error") sendToast(result.error);
      else if (result.toast) sendToast(result.toast);
      return result;
    },
    onOverlay: (state) => {
      const wasModal = stack.modal;
      stack.setOverlay(state);
      if (wasModal !== stack.modal) {
        native.setAltScrollMonitorEnabled(!stack.modal);
        reconciler.sync(undefined, false);
      }
    },
  });

  if (native.installAltScrollMonitor(win.getNativeWindowHandle())) {
    native.setAltScrollMonitorEnabled(!stack.modal);
    win.on("closed", () => native.uninstallAltScrollMonitor());
    const pumpAltScroll = async (): Promise<void> => {
      const delta = await native.nextAltScrollDelta();
      if (delta === null || !workspaceIsActive()) return;
      if (!stack.modal) {
        stack.scroll(delta);
      }
      void pumpAltScroll();
    };
    void pumpAltScroll();
  }

  ipcMain.on(DESKTOP_IPC_CHANNEL + ":center", (event) => {
    if (workspaceIsActive() && isTrustedIpcSender(event, ui, expectedUiUrl)) stack.centerFocused();
  });
  ipcMain.on(DESKTOP_IPC_CHANNEL + ":scroll", (event, delta: unknown) => {
    if (
      workspaceIsActive() &&
      stripSender(event) &&
      typeof delta === "number" &&
      Number.isFinite(delta)
    )
      stack.scroll(delta);
  });
  ipcMain.on(DESKTOP_IPC_CHANNEL + ":web-menu", (event, id: unknown) => {
    if (!workspaceIsActive() || !stripSender(event) || stack.modal || typeof id !== "string")
      return;
    const snapshot = workspace();
    const sheet = snapshot.sheets[snapshot.activeSheetIndex];
    const target = sheet?.komas.find((koma) => koma.id === id && koma.kind === "web");
    if (!target || !sheet || snapshot.mode === "overview") return;
    const bounds = stack.active.contentBoundsByKomaId.get(target.id);
    if (!bounds) return;
    if (sheet.focusedKomaId !== target.id) {
      executeWorkspaceCommand({ op: "focus-koma", komaId: target.id, reveal: false });
    }
    const menu = buildWebHeaderMenu(
      webRegistry,
      target.id,
      getShortcuts(),
      (action) => {
        if (!workspaceIsActive() || stack.modal) return;
        const current = workspace();
        if (current.sheets[current.activeSheetIndex]?.focusedKomaId !== target.id) return;
        if (action === "edit-focused-url") {
          ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, action);
          return;
        }
        if (action === "reload-ignoring-cache") {
          webRegistry.webManager.reload(target.id, { ignoreCache: true });
          return;
        }
        const result = executeWorkspaceCommand({ op: action });
        if (result.status === "error") sendToast(result.error);
        else if (result.toast) sendToast(result.toast);
      },
      sendToast,
    );
    const offset = stack.active.group.getBounds();
    menu?.popup({
      window: win,
      x: Math.round(offset.x + bounds.x + bounds.width - 20),
      y: Math.round(offset.y + bounds.y),
    });
  });
  ipcMain.on(DESKTOP_IPC_CHANNEL + ":resize-preview", (event, komaId: unknown, width: unknown) => {
    if (
      workspaceIsActive() &&
      stripSender(event) &&
      typeof komaId === "string" &&
      isValidKomaId(komaId) &&
      (width === null || (typeof width === "number" && Number.isFinite(width)))
    ) {
      stack.previewResize(komaId, width);
    }
  });
  ipcMain.handle(
    DESKTOP_IPC_CHANNEL,
    (event: IpcMainInvokeEvent, op: unknown, ...args: unknown[]) =>
      workspaceIsActive() ? handler(event, op, ...args) : undefined,
  );
}
