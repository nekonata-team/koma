import { runIfKomaExists, type WorkspaceActions } from "../workspace/actions.main.js";
import { clipboard, ipcMain, shell, WebContentsView, type BrowserWindow } from "electron";
import { TerminalPieMenuController } from "./terminal-pie-menu.main.js";
import { WebPieMenuController, createElectronPieMenuOverlay } from "./web-pie-menu.main.js";
import type { SheetStack } from "../sheet/sheet-stack.main.js";
import type {
  TerminalManager,
  TerminalContextMenuEvent,
} from "../terminal/terminal-manager.main.js";
import type { WebContextMenuEvent } from "../web/web-koma-manager.main.js";
import type { WebKomaRegistry } from "../web/web-koma-registry.main.js";
import { searchEngineUrl } from "../workspace/host-actions.main.js";
import { localPreloadPath, pieMenuUiPath, pieMenuUiUrl } from "../../platform/paths.js";
import { KomaId } from "../../platform/contract.js";

export async function attachPieMenu(
  win: BrowserWindow,
  stack: SheetStack,
  webRegistry: WebKomaRegistry,
  terminals: TerminalManager,
  actions: WorkspaceActions,
) {
  const { workspace, workspaceIsActive, executeWorkspaceCommand } = actions;
  // The overlay registers its IPC handlers before loadFile resolves.
  let webMenu: WebPieMenuController | undefined;
  let terminalMenu: TerminalPieMenuController | undefined;
  const pieMenuOverlay = await createElectronPieMenuOverlay({
    win,
    ipcMain,
    WebContentsViewCtor: WebContentsView,
    preloadPath: localPreloadPath(),
    htmlPath: pieMenuUiPath(),
    htmlUrl: pieMenuUiUrl(),
    onPick: (requestId, keyPath) => {
      if (!webMenu?.pick(requestId, keyPath)) {
        terminalMenu?.pick(requestId, keyPath);
      }
    },
    onCancel: (requestId, reason) => {
      if (!webMenu?.cancel(requestId, reason)) {
        terminalMenu?.cancel(requestId, reason);
      }
    },
  });
  const shared = {
    writeClipboard: (text: string) => clipboard.writeText(text),
    openExternalUrl: (url: string) => {
      void shell.openExternal(url).catch(() => {});
    },
    focusKoma: (komaId: KomaId) => {
      runIfKomaExists(actions, () => {
        executeWorkspaceCommand({ op: "focus-koma", komaId, reveal: false });
      });
    },
    closeKoma: (komaId: KomaId) => {
      runIfKomaExists(actions, () => {
        executeWorkspaceCommand({ op: "close-koma", komaId });
      });
    },
    getWindowBounds: () => {
      const [width, height] = win.getContentSize();
      return { x: 0, y: 0, width: width ?? 1200, height: height ?? 760 };
    },
  };
  webMenu = new WebPieMenuController(pieMenuOverlay, {
    webManager: webRegistry.webManager,
    ...shared,
    inspectInKoma: (komaId, x, y) => {
      webRegistry.openDevToolsInKoma(komaId, { x, y });
    },
    openWebKoma: (url, label) => {
      if (!workspaceIsActive()) return;
      executeWorkspaceCommand({
        op: "create-koma",
        kind: "web",
        target: url,
        ...(label ? { label } : {}),
      });
    },
  });
  terminalMenu = new TerminalPieMenuController(pieMenuOverlay, {
    ...shared,
    readClipboard: () => clipboard.readText(),
    pasteTerminal: (komaId, text) => {
      if (terminals.getSnapshot(komaId)) terminals.pasteText(komaId, text);
    },
    clearTerminal: (komaId) => {
      if (terminals.getSnapshot(komaId)) terminals.clearScreen(komaId);
    },
    searchSelection: (komaId, text) => {
      runIfKomaExists(actions, () => {
        executeWorkspaceCommand({ op: "focus-koma", komaId, reveal: false });
        const trimmed = text.trim();
        if (trimmed.length === 0) return;
        const url = searchEngineUrl(workspace().config.webSearchEngine, trimmed);
        const label = trimmed.length > 24 ? `${trimmed.slice(0, 23)}…` : trimmed;
        executeWorkspaceCommand({
          op: "create-koma",
          kind: "web",
          target: url,
          label,
          focus: true,
        });
      });
    },
    focusTerminalSurface: () => {
      stack.active.strip.webContents.focus();
    },
    duplicateKoma: (komaId) => {
      runIfKomaExists(actions, () => {
        executeWorkspaceCommand({ op: "focus-koma", komaId, reveal: false });
        executeWorkspaceCommand({ op: "duplicate-focused-koma" });
      });
    },
  });
  function cancel() {
    webMenu?.cancel(undefined, "blur");
    terminalMenu?.cancel(undefined, "blur");
  }
  win.on("blur", cancel);
  win.on("resize", cancel);
  return {
    openTerminal(event: TerminalContextMenuEvent) {
      webMenu?.cancel(undefined, "blur");
      terminalMenu?.handleContextMenu(event, stack.active.group.getBounds());
    },
    openWeb(event: WebContextMenuEvent) {
      terminalMenu?.cancel(undefined, "blur");
      webMenu?.handleContextMenu(event, stack.active.group.getBounds());
    },
    cancelWeb: () => webMenu?.cancel(),
    dispose() {
      win.off("blur", cancel);
      win.off("resize", cancel);
      webMenu?.dispose();
      terminalMenu?.dispose();
      webMenu = undefined;
      terminalMenu = undefined;
    },
  };
}
