import { app, clipboard, type BrowserWindow } from "electron";
import { getNativeBridge } from "../../platform/native.js";
import {
  DESKTOP_IPC_CHANNEL,
  INSTALL_KOMA_SKILL_COMMAND,
  type DesktopCommandRequest,
  type DesktopCommandResult,
  type NativeDesktopBridge,
  type NativeTerminalBridge,
} from "../../platform/contract.js";
import type { WorkspaceShortcutMatch } from "./shortcuts.main.js";
import type { OverviewCaptureCoordinator } from "../overview/capture-coordinator.main.js";
import type { SheetStack } from "../sheet/sheet-stack.main.js";
import type { TerminalManager } from "../terminal/terminal-manager.main.js";
import { setDefaultBrowser, showDefaultBrowser } from "../web/default-browser.main.js";
import type { WebKomaRegistry } from "../web/web-koma-registry.main.js";
import type { HostAction } from "../../platform/commands.shared.js";
import type { WorkspaceReconciler } from "./reconciler.main.js";

export interface HostActionContext {
  sessionId: string;
  native: NativeDesktopBridge;
  terminalNative: NativeTerminalBridge;
  webRegistry: WebKomaRegistry;
  reconciler: WorkspaceReconciler;
  executeCommand: (req: DesktopCommandRequest, source: "main" | "renderer") => DesktopCommandResult;
}

export function searchEngineUrl(
  engine: "duckduckgo" | "google" | "brave",
  query: string,
  native: NativeDesktopBridge = getNativeBridge(),
): string {
  return native.buildDesktopSearchUrl(engine, query);
}

export function resolveWebUrl(input: string, native: NativeDesktopBridge, engine: string): string {
  return native.resolveDesktopWebUrl(input, engine);
}

export function executeHostAction(
  ctx: HostActionContext,
  req: HostAction,
  source: "main" | "renderer",
): DesktopCommandResult {
  if (req.op === "show-default-browser" || req.op === "set-default-browser") {
    const snapshot = ctx.native.getDesktopWorkspace(ctx.sessionId);
    if (process.platform !== "darwin") {
      return {
        status: "error",
        snapshot,
        error: "Default browser commands require macOS",
      };
    }
    const toast =
      req.op === "show-default-browser" ? showDefaultBrowser(app) : setDefaultBrowser(app);
    return {
      status: "ok",
      snapshot,
      terminalLaunches: [],
      toast,
    };
  }

  if (req.op === "install-koma-skill") {
    // Send once to the interactive shell so Workspace restore never repeats the install.
    const result = ctx.executeCommand({ op: "create-koma", kind: "terminal", focus: true }, source);
    if (result.status !== "ok") return result;
    const id = result.terminalLaunches[0]?.komaId;
    if (!id || !ctx.terminalNative.terminalRunCommand(id, INSTALL_KOMA_SKILL_COMMAND)) {
      return {
        status: "error",
        snapshot: result.snapshot,
        error: "Could not start the Koma skill installer",
      };
    }
    return result;
  }

  const snapshot = ctx.native.getDesktopWorkspace(ctx.sessionId);
  const sheet = snapshot.sheets[snapshot.activeSheetIndex];
  const focusedKoma = sheet?.komas.find((k) => k.id === sheet.focusedKomaId);
  let toast: string | undefined;

  switch (req.op) {
    case "screenshot-focused-koma":
    case "copy-focused-koma-screenshot":
      // Screenshot capture runs asynchronously in the renderer command handler.
      break;
    case "retry-web-load":
    case "back-from-web-error":
      if (
        sheet?.komas.some((k) => k.id === req.komaId) &&
        ctx.webRegistry.webManager.getState(req.komaId)?.lastError
      ) {
        if (req.op === "retry-web-load") ctx.webRegistry.webManager.reload(req.komaId);
        else ctx.webRegistry.webManager.goBack(req.komaId);
      }
      break;
    case "reload-focused-web":
      if (focusedKoma?.kind === "web") ctx.webRegistry.webManager.reload(focusedKoma.id);
      break;
    case "history-back-focused-web":
      if (focusedKoma?.kind === "web") ctx.webRegistry.webManager.goBack(focusedKoma.id);
      break;
    case "history-forward-focused-web":
      if (focusedKoma?.kind === "web") ctx.webRegistry.webManager.goForward(focusedKoma.id);
      break;
    case "open-devtools":
      if (focusedKoma?.kind === "web") ctx.webRegistry.toggleDevToolsInKoma(focusedKoma.id);
      break;
    case "toggle-vimium":
      if (focusedKoma?.kind === "web") {
        const effective = ctx.webRegistry.bridges.isVimiumEnabled(
          focusedKoma.id,
          focusedKoma.detail,
        );
        const next = effective ? "disabled" : "enabled";
        ctx.webRegistry.bridges.setVimiumOverride(focusedKoma.id, next);
        ctx.executeCommand(
          {
            op: "set-web-vimium-override",
            komaId: focusedKoma.id,
            vimiumOverride: next === "enabled",
          },
          source,
        );
        toast = next === "enabled" ? "Vimium enabled for Koma" : "Vimium disabled for Koma";
      }
      break;
    case "navigate-focused-web": {
      const target = req.target.trim();
      if (focusedKoma?.kind === "web" && target) {
        let url: string;
        try {
          url = resolveWebUrl(target, ctx.native, snapshot.config.webSearchEngine);
        } catch (err: unknown) {
          return {
            status: "error",
            snapshot,
            error: err instanceof Error ? err.message : String(err),
          };
        }
        void ctx.webRegistry.webManager.navigate(focusedKoma.id, url).catch(() => {});
      }
      break;
    }
    case "copy-focused-koma-id":
      if (focusedKoma) {
        void clipboard.writeText(focusedKoma.id);
        toast = `Copied Koma ID: ${focusedKoma.id}`;
      }
      break;
    case "copy-current-sheet-id":
      if (sheet) {
        void clipboard.writeText(sheet.id);
        toast = `Copied Sheet ID: ${sheet.id}`;
      }
      break;
  }

  if (source === "renderer") ctx.reconciler.sync(snapshot);
  else ctx.reconciler.scheduleChange();
  return { status: "ok", snapshot, terminalLaunches: [], ...(toast ? { toast } : {}) };
}

export interface WorkspaceShortcutContext {
  win: BrowserWindow;
  sessionId: string;
  native: NativeDesktopBridge;
  stack: SheetStack;
  overview: OverviewCaptureCoordinator;
  webRegistry: WebKomaRegistry;
  terminals: TerminalManager;
  reconciler: WorkspaceReconciler;
  cancelWebMenu: () => void;
  executeCommand: (req: DesktopCommandRequest) => void;
}

export function dispatchWorkspaceShortcut(
  ctx: WorkspaceShortcutContext,
  action: WorkspaceShortcutMatch,
): void {
  if (!ctx.win.isFocused()) return;
  const inOverview =
    ctx.overview.isNativeHidden() ||
    ctx.native.getDesktopWorkspace(ctx.sessionId).mode === "overview";

  if (typeof action !== "string") {
    if (ctx.stack.modal || inOverview) return;
    ctx.cancelWebMenu();
    ctx.executeCommand({ op: "palette-open", target: action.input });
    return;
  }

  if (
    ctx.stack.modal &&
    !inOverview &&
    action !== "palette" &&
    action !== "sheet-overlay" &&
    action !== "drawer" &&
    action !== "notifications" &&
    action !== "status" &&
    action !== "shortcuts"
  ) {
    return;
  }
  ctx.cancelWebMenu();

  if (inOverview) {
    switch (action) {
      case "content-zoom-in":
        ctx.stack.overlay.webContents.send(
          `${DESKTOP_IPC_CHANNEL}:workspace-shortcut`,
          "overview-zoom-in",
        );
        return;
      case "content-zoom-out":
        ctx.stack.overlay.webContents.send(
          `${DESKTOP_IPC_CHANNEL}:workspace-shortcut`,
          "overview-zoom-out",
        );
        return;
      case "content-zoom-reset":
        ctx.stack.overlay.webContents.send(
          `${DESKTOP_IPC_CHANNEL}:workspace-shortcut`,
          "overview-zoom-reset",
        );
        return;
      case "reload-focused-web":
      case "history-back-focused-web":
      case "history-forward-focused-web":
      case "open-devtools":
      case "create-terminal":
      case "close-focused-koma":
      case "close-focused-koma-focus-left":
      case "request-close-current-sheet":
      case "duplicate-focused-koma":
      case "reopen-closed-koma":
      case "add-sheet":
      case "stow-focused-to-drawer":
      case "toggle-maximize-focused-koma":
      case "cycle-width-preset":
      case "resize-koma-wider":
      case "resize-koma-narrower":
      case "toggle-vimium":
      case "edit-focused-url":
      case "rename-focused-koma":
      case "rename-current-sheet":
      case "width-mode":
      case "center-focused-koma":
      case "copy-focused-koma-id":
      case "copy-current-sheet-id":
      case "screenshot-focused-koma":
      case "copy-focused-koma-screenshot":
      case "enter-content-input":
      case "toggle-input-mode":
      case "sheet-overlay":
        return;
      case "drawer":
      case "exit-overview":
      case "focus-next-koma":
      case "focus-prev-koma":
      case "move-koma-left":
      case "move-koma-right":
      case "move-koma-sheet-next":
      case "move-koma-sheet-prev":
      case "notifications":
      case "overview-zoom-in":
      case "overview-zoom-out":
      case "overview-zoom-reset":
      case "palette":
      case "reload-config":
      case "shortcuts":
      case "status":
      case "switch-sheet-1":
      case "switch-sheet-2":
      case "switch-sheet-3":
      case "switch-sheet-4":
      case "switch-sheet-5":
      case "switch-sheet-6":
      case "switch-sheet-7":
      case "switch-sheet-8":
      case "switch-sheet-9":
      case "switch-sheet-next":
      case "switch-sheet-next-wrap":
      case "switch-sheet-prev":
      case "switch-sheet-prev-wrap":
      case "toggle-overview":
        break;
    }
  }

  const focusedWebId = ctx.reconciler.focusedWebId;

  switch (action) {
    case "toggle-overview":
    case "palette":
    case "toggle-input-mode":
    case "sheet-overlay":
    case "drawer":
    case "notifications":
    case "status":
    case "shortcuts":
    case "request-close-current-sheet":
    case "edit-focused-url":
    case "rename-focused-koma":
    case "rename-current-sheet":
    case "center-focused-koma":
    case "overview-zoom-in":
    case "overview-zoom-out":
    case "overview-zoom-reset":
    case "screenshot-focused-koma":
    case "copy-focused-koma-screenshot":
      ctx.stack.overlay.webContents.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, action);
      return;
    case "reload-focused-web":
      if (focusedWebId) ctx.webRegistry.webManager.reload(focusedWebId);
      return;
    case "history-back-focused-web":
      if (focusedWebId) ctx.webRegistry.webManager.goBack(focusedWebId);
      return;
    case "history-forward-focused-web":
      if (focusedWebId) ctx.webRegistry.webManager.goForward(focusedWebId);
      return;
    case "open-devtools":
      if (focusedWebId) ctx.webRegistry.toggleDevToolsInKoma(focusedWebId);
      return;
    case "content-zoom-in":
    case "content-zoom-out":
    case "content-zoom-reset": {
      if (focusedWebId) {
        if (action === "content-zoom-in") ctx.webRegistry.webManager.zoomIn(focusedWebId);
        else if (action === "content-zoom-out") ctx.webRegistry.webManager.zoomOut(focusedWebId);
        else ctx.webRegistry.webManager.resetZoom(focusedWebId);
        return;
      }
      const snap = ctx.native.getDesktopWorkspace(ctx.sessionId);
      const focusedKomaId = snap.sheets[snap.activeSheetIndex]?.focusedKomaId;
      if (focusedKomaId && ctx.terminals.getSnapshot(focusedKomaId)) {
        if (action === "content-zoom-in") ctx.terminals.adjustZoom(focusedKomaId, 1);
        else if (action === "content-zoom-out") ctx.terminals.adjustZoom(focusedKomaId, -1);
        else ctx.terminals.adjustZoom(focusedKomaId, 0);
      }
      return;
    }
    case "create-terminal":
      ctx.executeCommand({ op: "create-koma", kind: "terminal" });
      return;
    case "close-focused-koma-focus-left":
      ctx.executeCommand({ op: "close-focused-koma", preferLeft: true });
      return;
    case "close-focused-koma":
    case "duplicate-focused-koma":
    case "reopen-closed-koma":
    case "add-sheet":
    case "stow-focused-to-drawer":
    case "toggle-maximize-focused-koma":
    case "cycle-width-preset":
    case "toggle-vimium":
    case "copy-focused-koma-id":
    case "copy-current-sheet-id":
    case "reload-config":
    case "exit-overview":
      ctx.executeCommand({ op: action });
      return;
    case "enter-content-input":
      ctx.executeCommand({ op: "set-input-mode", mode: "content-input" });
      return;
    case "width-mode":
      ctx.executeCommand({ op: "set-input-mode", mode: "width-mode" });
      return;
    case "resize-koma-wider":
      ctx.executeCommand({ op: "resize-focused-koma", step: 1 });
      return;
    case "resize-koma-narrower":
      ctx.executeCommand({ op: "resize-focused-koma", step: -1 });
      return;
    case "focus-prev-koma":
      ctx.executeCommand({ op: "focus-relative-koma", delta: -1 });
      return;
    case "focus-next-koma":
      ctx.executeCommand({ op: "focus-relative-koma", delta: 1 });
      return;
    case "move-koma-left":
      ctx.executeCommand({ op: "move-focused-koma", delta: -1 });
      return;
    case "move-koma-right":
      ctx.executeCommand({ op: "move-focused-koma", delta: 1 });
      return;
    case "switch-sheet-prev":
      ctx.executeCommand({ op: "switch-sheet-relative", delta: -1, wrap: false });
      return;
    case "switch-sheet-next":
      ctx.executeCommand({ op: "switch-sheet-relative", delta: 1, wrap: false });
      return;
    case "switch-sheet-prev-wrap":
      ctx.executeCommand({ op: "switch-sheet-relative", delta: -1, wrap: true });
      return;
    case "switch-sheet-next-wrap":
      ctx.executeCommand({ op: "switch-sheet-relative", delta: 1, wrap: true });
      return;
    case "move-koma-sheet-prev":
      ctx.executeCommand({ op: "move-focused-koma-to-sheet", delta: -1 });
      return;
    case "move-koma-sheet-next":
      ctx.executeCommand({ op: "move-focused-koma-to-sheet", delta: 1 });
      return;
    case "switch-sheet-1":
    case "switch-sheet-2":
    case "switch-sheet-3":
    case "switch-sheet-4":
    case "switch-sheet-5":
    case "switch-sheet-6":
    case "switch-sheet-7":
    case "switch-sheet-8":
    case "switch-sheet-9":
      ctx.executeCommand({ op: "switch-sheet", index: Number(action.slice(-1)) - 1 });
      return;
    default:
      return action satisfies never;
  }
}
