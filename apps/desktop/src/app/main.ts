import {
  app,
  clipboard,
  desktopCapturer,
  ipcMain,
  Menu,
  nativeImage,
  nativeTheme,
  screen,
  session as electronSession,
  shell,
  WebContentsView,
  type IpcMainInvokeEvent,
  type WebContents,
} from "electron";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { OverviewCaptureCoordinator } from "../features/overview/capture-coordinator.main.js";
import { createOverviewDiskCache } from "../features/overview/disk-cache.main.js";
import { TerminalPieMenuController } from "../features/pie-menu/terminal-pie-menu.main.js";
import {
  WebPieMenuController,
  createElectronPieMenuOverlay,
} from "../features/pie-menu/web-pie-menu.main.js";
import { DesktopIpcRuntime } from "../features/profile/desktop-ipc-runtime.main.js";
import {
  applyElectronProfilePaths,
  parseStartupArgs,
  startProfileSession,
  type ParsedStartupArgs,
  type ProfileSessionOutcome,
} from "../features/profile/profile.main.js";
import { SheetStack } from "../features/sheet/sheet-stack.main.js";
import {
  computeTerminalGrid,
  computeWorkspaceContentBounds,
  usableWidth,
  type TerminalCellMetrics,
} from "../features/sheet/layout.shared.js";
import { TerminalManager } from "../features/terminal/terminal-manager.main.js";
import { restoreSessionCookies, saveSessionCookies } from "../features/web/session-cookies.main.js";
import { attachToastStack } from "../features/overlays/toast-stack.main.js";
import { attachWebDialogs } from "../features/web/dialogs.main.js";
import { WebKomaRegistry } from "../features/web/web-koma-registry.main.js";
import { buildWebHeaderMenu } from "../features/web/web-header-menu.main.js";
import type { WebNavEvent, WebNavUiActionKind } from "../features/web/web-bridges.main.js";
import {
  dispatchWorkspaceShortcut,
  executeHostAction,
  searchEngineUrl,
  resolveWebUrl,
} from "../features/workspace/host-actions.main.js";
import {
  DesktopLifecycleCoordinator,
  executeSheetClose,
} from "../features/workspace/lifecycle.main.js";
import { screenshotFocusedKoma } from "../features/workspace/screenshot.main.js";
import {
  WorkspaceReconciler,
  formatProfileLabel,
  formatWindowTitle,
} from "../features/workspace/reconciler.main.js";
import {
  buildApplicationMenuTemplate,
  matchWorkspaceShortcut,
  type WorkspaceShortcutMatch,
} from "../features/workspace/shortcuts.main.js";
import { createDesktopIpcHandler } from "../platform/ipc-handler.js";
import { loadNativeBridge, loadTerminalBridge } from "../platform/native.js";
import {
  localPreloadPath,
  overlayUiUrl,
  pieMenuUiPath,
  pieMenuUiUrl,
  resolveDesktopAssetPath,
  stripUiUrl,
} from "../platform/paths.js";
import { monitorProcesses } from "./process-monitor.main.js";
import { createMainWindow } from "../platform/window.js";
import { isValidKomaId } from "../shared/ids.js";
import {
  DESKTOP_IPC_CHANNEL,
  KomaId,
  isHostAction,
  isTrustedIpcSender,
  toNativeCommandRequest,
  type DesktopCommandRequest,
  type DesktopCommandResult,
  type DesktopConfigSnapshot,
  type TerminalFrame,
} from "../shared/contract.js";

let native: ReturnType<typeof loadNativeBridge>;
let parsed: ParsedStartupArgs;
let sessionOutcome: ProfileSessionOutcome;
let smokeTempDir: string | null = null;
const pendingOpenUrls: string[] = [];
let openExternalUrlHandler: ((url: string) => void) | null = null;

function isWebUrl(url: string): boolean {
  return /^https?:\/\//i.test(url);
}

function resolveDark(cfg: DesktopConfigSnapshot): boolean {
  return (
    cfg.themeAppearance === "dark" ||
    (cfg.themeAppearance === "system" && nativeTheme.shouldUseDarkColors)
  );
}

app.on("open-url", (event, url) => {
  event.preventDefault();
  if (!isWebUrl(url)) return;
  if (openExternalUrlHandler) {
    openExternalUrlHandler(url);
  } else {
    pendingOpenUrls.push(url);
  }
});

try {
  app.setName("Koma");
  parsed = parseStartupArgs(process.argv.slice(1));
  if (app.isPackaged && parsed.smoke) {
    throw new Error("--smoke is only available in development builds");
  }
  native = loadNativeBridge();
  const startupEnv: Record<string, string | undefined> = parsed.smoke
    ? (() => {
        smokeTempDir = mkdtempSync(join(tmpdir(), "koma-desktop-smoke-"));
        parsed.private = true;
        parsed.profile = undefined;
        return {
          ...process.env,
          KOMA_STATE_DIR: smokeTempDir,
          KOMA_CONFIG: join(smokeTempDir, "config.toml"),
          KOMA_SOCKET: undefined,
        };
      })()
    : process.env;

  if (parsed.smoke || process.env.KOMA_HEADLESS === "1") {
    app.dock?.hide();
  }

  sessionOutcome = startProfileSession(
    native,
    parsed,
    startupEnv,
    app.isPackaged ? undefined : app.getAppPath(),
    nativeTheme.shouldUseDarkColors,
  );
  if (sessionOutcome.kind === "delegated") {
    app.exit(0);
  } else {
    applyElectronProfilePaths(app, sessionOutcome.session);
    app.commandLine.appendSwitch("disable-blink-features", "AutomationControlled");
    if (!app.commandLine.hasSwitch("remote-debugging-port")) {
      app.commandLine.appendSwitch("remote-debugging-address", "127.0.0.1");
      app.commandLine.appendSwitch("remote-debugging-port", "0");
    }
  }
} catch (err: unknown) {
  console.error("Failed to initialize Koma Desktop:", err);
  if (smokeTempDir !== null) {
    rmSync(smokeTempDir, { recursive: true, force: true });
  }
  app.exit(1);
  throw err;
}

let activeCoordinator: DesktopLifecycleCoordinator | null = null;
let activePieMenu: WebPieMenuController | null = null;
let activeTerminalPieMenu: TerminalPieMenuController | null = null;
let terminalPollTimer: ReturnType<typeof setInterval> | null = null;
let shuttingDown = false;

function shutdownApp(): void {
  if (shuttingDown) return;
  shuttingDown = true;
  native.uninstallAltScrollMonitor();
  if (terminalPollTimer !== null) {
    clearInterval(terminalPollTimer);
    terminalPollTimer = null;
  }
  activePieMenu?.dispose();
  activePieMenu = null;
  activeTerminalPieMenu?.dispose();
  activeTerminalPieMenu = null;
  activeCoordinator?.shutdown();
  if (smokeTempDir !== null) {
    rmSync(smokeTempDir, { recursive: true, force: true });
    smokeTempDir = null;
  }
}

app.on("window-all-closed", () => {
  app.quit();
});

async function bootstrap(): Promise<void> {
  if (sessionOutcome.kind === "delegated") {
    return;
  }
  const { session } = sessionOutcome;
  for (const warning of session.warnings) {
    console.warn(`[koma:startup] ${warning}`);
  }

  const isHeadless = parsed.smoke || process.env.KOMA_HEADLESS === "1";
  if (!isHeadless && !app.isPackaged) {
    const icon = nativeImage.createFromPath(resolveDesktopAssetPath("icon_1024.png"));
    if (!icon.isEmpty()) app.dock?.setIcon(icon);
  }
  const browsing = electronSession.fromPartition(session.webPartition);
  if (!app.isPackaged && !isHeadless) monitorProcesses(browsing);
  if (!session.isPrivate && !parsed.smoke) {
    await restoreSessionCookies(browsing).catch(() =>
      console.warn("Could not restore session cookies"),
    );
  }
  const profileLabel = formatProfileLabel(session.profileId, session.isPrivate);
  const win = createMainWindow({
    show: !isHeadless,
    title: formatWindowTitle(profileLabel, "content-input"),
  });
  const expectedUiUrl = overlayUiUrl();
  const expectedStripUrl = stripUiUrl();
  let reconciler!: WorkspaceReconciler;
  const stack = new SheetStack(win, () => reconciler.sync(undefined, false));
  const ui = stack.overlay.webContents;
  const workspaceIsActive = () => !shuttingDown && !win.isDestroyed() && !ui.isDestroyed();
  const { showToast: sendToast, onDownloadUpdate } = attachToastStack(win, ui, expectedUiUrl);
  let nextPromptRequestId = 1;
  const pendingAuthPrompts = new Map<
    number,
    (creds: { username: string; password: string } | null) => void
  >();
  const pendingMediaPrompts = new Map<
    number,
    (sel: { sourceId: string; audio: boolean } | null) => void
  >();
  let nextTerminalScreenshotRequestId = 1;
  const pendingTerminalScreenshots = new Map<
    number,
    (result: { png?: Buffer; error?: Error }) => void
  >();
  function renderTerminalFrameInStrip(frame: TerminalFrame): Promise<Buffer> {
    const stripWc = stack.active.strip.webContents;
    if (!workspaceIsActive() || stripWc.isDestroyed()) {
      return Promise.reject(new Error("Terminal renderer unavailable"));
    }
    const requestId = nextTerminalScreenshotRequestId++;
    return new Promise<Buffer>((resolve, reject) => {
      const failGone = () => finish({ error: new Error("Terminal renderer unavailable") });
      const timer = setTimeout(() => {
        finish({ error: new Error("Terminal screenshot timed out") });
      }, 10_000);
      function finish(result: { png?: Buffer; error?: Error }) {
        if (!pendingTerminalScreenshots.delete(requestId)) return;
        clearTimeout(timer);
        stripWc.removeListener("destroyed", failGone);
        stripWc.removeListener("render-process-gone", failGone);
        if (result.png) {
          resolve(result.png);
        } else {
          reject(result.error ?? new Error("Terminal screenshot unavailable"));
        }
      }
      pendingTerminalScreenshots.set(requestId, finish);
      stripWc.once("destroyed", failGone);
      stripWc.once("render-process-gone", failGone);
      stripWc.send(`${DESKTOP_IPC_CHANNEL}:terminal-screenshot-request`, requestId, frame);
    });
  }
  function requestSourcePrompt<T>(
    kind: "auth" | "display-media",
    pending: Map<number, (result: T | null) => void>,
    source: WebContents,
    prompt: object,
  ): Promise<T | null> {
    if (!workspaceIsActive() || source.isDestroyed()) return Promise.resolve(null);
    const requestId = nextPromptRequestId++;
    return new Promise((resolve) => {
      function finish(result: T | null) {
        if (!pending.delete(requestId)) return;
        source.removeListener("destroyed", cancel);
        resolve(result);
      }
      function cancel() {
        finish(null);
        if (workspaceIsActive()) {
          ui.send(`${DESKTOP_IPC_CHANNEL}:${kind}-prompt-cancelled`, requestId);
        }
      }
      pending.set(requestId, finish);
      source.once("destroyed", cancel);
      ui.send(`${DESKTOP_IPC_CHANNEL}:${kind}-prompt`, { ...prompt, requestId });
    });
  }

  const clearPendingPrompts = () => {
    for (const finish of pendingAuthPrompts.values()) finish(null);
    for (const finish of pendingMediaPrompts.values()) finish(null);
    for (const finish of pendingTerminalScreenshots.values()) {
      finish({ error: new Error("Desktop window closed") });
    }
  };
  win.on("closed", clearPendingPrompts);

  ipcMain.handle(
    `${DESKTOP_IPC_CHANNEL}:auth-response`,
    (event: IpcMainInvokeEvent, requestId: unknown, creds: unknown) => {
      if (!isTrustedIpcSender(event, ui, expectedUiUrl)) {
        throw new Error("Rejected auth response from untrusted sender");
      }
      if (typeof requestId !== "number") return;
      const resolve = pendingAuthPrompts.get(requestId);
      if (!resolve) return;
      if (
        creds &&
        typeof creds === "object" &&
        "username" in creds &&
        typeof creds.username === "string" &&
        "password" in creds &&
        typeof creds.password === "string"
      ) {
        resolve({
          username: creds.username,
          password: creds.password,
        });
      } else {
        resolve(null);
      }
    },
  );

  ipcMain.handle(
    `${DESKTOP_IPC_CHANNEL}:display-media-response`,
    (event: IpcMainInvokeEvent, requestId: unknown, sel: unknown) => {
      if (!isTrustedIpcSender(event, ui, expectedUiUrl)) {
        throw new Error("Rejected display media response from untrusted sender");
      }
      if (typeof requestId !== "number") return;
      const resolve = pendingMediaPrompts.get(requestId);
      if (!resolve) return;
      if (sel && typeof sel === "object" && "sourceId" in sel && typeof sel.sourceId === "string") {
        resolve({
          sourceId: sel.sourceId,
          audio: "audio" in sel && Boolean(sel.audio),
        });
      } else {
        resolve(null);
      }
    },
  );
  const stripSender = (event: IpcMainInvokeEvent | Electron.IpcMainEvent) =>
    isTrustedIpcSender(event, stack.active.strip.webContents, expectedStripUrl);
  const anyStripSender = (event: IpcMainInvokeEvent | Electron.IpcMainEvent) =>
    stack.layers.some((layer) =>
      isTrustedIpcSender(event, layer.strip.webContents, expectedStripUrl),
    );
  let terminalMetrics: TerminalCellMetrics | undefined;
  ipcMain.on(`${DESKTOP_IPC_CHANNEL}:terminal-metrics`, (event, raw: unknown) => {
    if (!anyStripSender(event)) return;
    if (!raw || typeof raw !== "object") return;
    const cellW = "cellW" in raw && typeof raw.cellW === "number" ? raw.cellW : NaN;
    const cellH = "cellH" in raw && typeof raw.cellH === "number" ? raw.cellH : NaN;
    const dpr = "dpr" in raw && typeof raw.dpr === "number" ? raw.dpr : NaN;
    if (
      !Number.isFinite(cellW) ||
      cellW <= 0 ||
      !Number.isFinite(cellH) ||
      cellH <= 0 ||
      !Number.isFinite(dpr) ||
      dpr <= 0
    ) {
      return;
    }
    if (
      terminalMetrics &&
      terminalMetrics.cellW === cellW &&
      terminalMetrics.cellH === cellH &&
      terminalMetrics.dpr === dpr
    ) {
      return;
    }
    terminalMetrics = { cellW, cellH, dpr };
    if (!workspaceIsActive()) return;
    const allContentBounds = computeWorkspaceContentBounds(workspace(), getDefaultBounds());
    for (const komaId of terminals.listKomaIds()) {
      const term = terminals.getSnapshot(komaId);
      if (!term || term.visible) continue;
      const layoutBounds = allContentBounds.get(komaId);
      if (layoutBounds) {
        terminals.syncLayoutBounds(komaId, layoutBounds, terminalMetrics);
      }
    }
  });
  ipcMain.on(
    `${DESKTOP_IPC_CHANNEL}:terminal-screenshot-response`,
    (event, requestId: unknown, result: unknown) => {
      if (!anyStripSender(event)) return;
      if (typeof requestId !== "number") return;
      const finish = pendingTerminalScreenshots.get(requestId);
      if (!finish) return;
      if (result && typeof result === "object") {
        if ("png" in result && result.png instanceof Uint8Array && result.png.byteLength > 0) {
          finish({ png: Buffer.from(result.png) });
          return;
        }
        if ("error" in result && typeof result.error === "string" && result.error.length > 0) {
          finish({ error: new Error(result.error) });
          return;
        }
      }
      finish({ error: new Error("Terminal screenshot unavailable") });
    },
  );

  let webRegistry!: WebKomaRegistry;
  let ipcRuntime!: DesktopIpcRuntime;

  async function captureView(komaId: KomaId, kind?: "web" | "terminal") {
    const raw = webRegistry.getRawView(komaId);
    if (kind && kind !== (raw ? "web" : "terminal")) return null;
    let image: Electron.NativeImage;
    if (raw) {
      image = await raw.webContents.capturePage();
    } else {
      const frame = stack.active.contentBoundsByKomaId.get(komaId);
      if (!frame) return null;
      image = await stack.active.strip.webContents.capturePage({
        x: Math.round(frame.x),
        y: Math.round(frame.y),
        width: Math.round(frame.width),
        height: Math.round(frame.height),
      });
    }
    return image.isEmpty() ? null : image;
  }

  const overviewDiskCache =
    !session.isPrivate && !parsed.smoke && session.stateDir
      ? createOverviewDiskCache(join(session.stateDir, "thumbnails"))
      : undefined;

  const overview = new OverviewCaptureCoordinator({
    isViewVisible: (komaId) => {
      if (stack.active.contentBoundsByKomaId.has(komaId) && !webRegistry.hasRawView(komaId))
        return true;
      const snap = webRegistry.views.getSnapshot(komaId);
      return Boolean(
        snap && !snap.disposed && snap.state === "active" && snap.visibility === "visible",
      );
    },
    captureView: async (komaId) => {
      const image = await captureView(komaId);
      if (!image) return null;
      const { width } = image.getSize();
      const thumb = width > 960 ? image.resize({ width: 960, quality: "good" }) : image;
      return `data:image/jpeg;base64,${thumb.toJPEG(80).toString("base64")}`;
    },
    setNativeViewsHidden: (hidden) => {
      webRegistry.views.setOverviewHidden(hidden);
      if (!hidden) queueMicrotask(() => reconciler.sync());
    },
    diskCache: overviewDiskCache,
    diskCacheEnabled: session.config.cacheThumbnails,
  });

  const terminalNative = loadTerminalBridge();
  const terminals = new TerminalManager({
    native: terminalNative,
    clipboard,
    openExternal: (url) => {
      void shell.openExternal(url).catch(() => {});
    },
    defaultZoom: 1.0,
    events: {
      onTitleChanged: (komaId, title) => {
        try {
          executeWorkspaceCommand({
            op: "update-terminal-title",
            komaId,
            label: title,
          });
        } catch {
          // Ignore if already closed or shutting down.
        }
      },
      onPwdChanged: (komaId, cwd) => {
        try {
          executeWorkspaceCommand({
            op: "update-terminal-cwd",
            komaId,
            target: cwd,
          });
        } catch {
          // Ignore if already closed or shutting down.
        }
      },
      onExited: (komaId) => {
        try {
          executeWorkspaceCommand({ op: "close-koma", komaId });
        } catch {
          // Ignore if already closed or shutting down.
        }
      },
      onBell: (komaId) => {
        try {
          executeWorkspaceCommand({
            op: "push-notification",
            komaId,
            label: "Terminal Bell",
            target: "Attention requested",
          });
          sendToast("Terminal Bell — Attention requested");
        } catch {
          // Ignore if session is shutting down.
        }
      },
      onPromptStarted: (komaId) => {
        try {
          if (workspace().statuses.some((s) => s.komaId === komaId)) {
            executeWorkspaceCommand({ op: "clear-active-status", komaId });
          }
        } catch {
          // Ignore if session is shutting down.
        }
      },
      onContextMenu: (event) => {
        activePieMenu?.cancel(undefined, "blur");
        activeTerminalPieMenu?.handleContextMenu(event, stack.active.group.getBounds());
      },
      onPromptSubmitted: (komaId) => {
        try {
          if (
            workspace().statuses.some(
              (s) => s.komaId === komaId && (s.state === "done" || s.state === "error"),
            )
          ) {
            executeWorkspaceCommand({ op: "clear-completed-status", komaId });
          }
        } catch {
          // Ignore if session is shutting down.
        }
      },
      onNotification: (komaId, title, body) => {
        try {
          executeWorkspaceCommand({
            op: "push-notification",
            komaId,
            label: title,
            target: body,
          });
          const summary = title && body ? `${title} — ${body}` : title || body;
          if (summary) sendToast(summary);
        } catch {
          // Ignore if session is shutting down.
        }
      },
      onProgramStatus: (komaId, status) => {
        try {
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
        } catch {
          // Ignore if session is shutting down.
        }
      },
    },
  });

  let workspaceShortcuts = session.config.workspaceShortcuts;
  const runShortcut = (action: WorkspaceShortcutMatch) =>
    dispatchWorkspaceShortcut(
      {
        win,
        sessionId: session.sessionId,
        native,
        stack,
        overview,
        webRegistry,
        terminals,
        reconciler,
        getPieMenu: () => activePieMenu,
        executeCommand: (req) => {
          const result = executeWorkspaceCommand(req);
          if (result.toast) sendToast(result.toast);
        },
      },
      action,
    );

  const routeWorkspaceInput = (event: Electron.Event, input: Electron.Input) => {
    if (!workspaceIsActive() || !win.isFocused()) return;
    const action = matchWorkspaceShortcut(workspaceShortcuts, input);
    if (!action) return;
    event.preventDefault();
    if (
      input.type === "keyDown" &&
      (!input.isAutoRepeat ||
        (typeof action === "string" &&
          (action.startsWith("switch-sheet-") ||
            action === "focus-prev-koma" ||
            action === "focus-next-koma")))
    ) {
      runShortcut(action);
    }
  };
  ui.on("before-input-event", routeWorkspaceInput);
  for (const layer of stack.layers) {
    layer.strip.webContents.on("before-input-event", routeWorkspaceInput);
  }

  let lastWebToast = -Infinity;
  const dialogs = attachWebDialogs(win, ui, expectedUiUrl);
  webRegistry = new WebKomaRegistry({
    onDownloadUpdate,
    attachPrompt: dialogs.attachPrompt,
    requestDialog: dialogs.requestDialog,
    win,
    stack,
    partition: session.webPartition,
    resolveWebUrl: (input) => resolveWebUrl(input, native, workspace().config.webSearchEngine),
    profileKey: session.profileId ?? session.sessionId,
    stateDir: session.stateDir,
    isPrivate: session.isPrivate,
    config: session.config,
    routeWorkspaceInput,
    onCreateChildKoma: (openerKomaId, url, foreground) => {
      const result = executeWorkspaceCommand({
        op: "create-koma",
        kind: "web",
        target: url,
        komaId: openerKomaId,
        focus: foreground,
      });
      if (!result.createdKomaId) throw new Error("Missing child Koma ID");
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
      if (!result.createdKomaId) throw new Error("Missing DevTools Koma ID");
      return result.createdKomaId;
    },
    onLoadErrorChanged: () => reconciler.scheduleChange(false),
    onUrlCommitted: (komaId, url) => {
      try {
        if (native.updateDesktopWebUrl(session.sessionId, komaId, url)) {
          reconciler.scheduleChange();
        }
      } catch {
        // Ignore if session is shutting down or KomaId is not in Rust state yet.
      }
    },
    onSnapshotInvalidated: (komaId, reason) => overview.invalidate(komaId, reason),
    onContextMenu: (event) => {
      activeTerminalPieMenu?.cancel(undefined, "blur");
      activePieMenu?.handleContextMenu(event, stack.active.group.getBounds());
    },
    onFocusKoma: (komaId) => {
      try {
        reconciler.focusWorkspaceKoma(komaId);
      } catch {
        // Ignore invalid target komaId.
      }
    },
    onNotification: (komaId, title, body) => {
      try {
        const { snapshot } = executeWorkspaceCommand({
          op: "push-notification",
          komaId,
          label: title,
          target: body,
        });
        const note = snapshot.notifications.at(-1);
        if (note && win.isFocused() && performance.now() - lastWebToast >= 4000) {
          lastWebToast = performance.now();
          sendToast(
            [note.sourceContext, note.title, note.body].filter(Boolean).join(" — "),
            note.id,
          );
        }
      } catch {
        // Ignore if session is shutting down.
      }
    },
    onViewClosed: (komaId) => {
      ipcRuntime.cancelForKoma(komaId, `Koma closed: ${komaId}`);
    },
    onScrollStrip: (delta) => stack.scroll(delta),
    onToast: sendToast,
    onExecuteCommand: (req) => {
      if (!workspaceIsActive()) return;
      try {
        executeWorkspaceCommand(req);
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
          const snap = native.getDesktopWorkspace(session.sessionId);
          const first = snap.sheets[snap.activeSheetIndex]?.komas[0];
          if (first) executeWorkspaceCommand({ op: "focus-koma", komaId: first.id });
          return;
        }
        case "focus-last-koma": {
          const snap = native.getDesktopWorkspace(session.sessionId);
          const komas = snap.sheets[snap.activeSheetIndex]?.komas ?? [];
          const last = komas[komas.length - 1];
          if (last) executeWorkspaceCommand({ op: "focus-koma", komaId: last.id });
          return;
        }
        case "copy-sheet-id":
          executeWorkspaceCommand({ op: "copy-current-sheet-id" });
          return;
        case "keep-in-drawer":
          if (event.url) {
            const snap = native.getDesktopWorkspace(session.sessionId);
            const prevFocusedId = snap.sheets[snap.activeSheetIndex]?.focusedKomaId ?? undefined;
            const created = executeWorkspaceCommand({
              op: "create-koma",
              kind: "web",
              target: event.url,
              komaId: event.komaId,
              focus: true,
            });
            if (created.createdKomaId) {
              executeWorkspaceCommand({ op: "stow-focused-to-drawer" });
              if (prevFocusedId && prevFocusedId !== created.createdKomaId) {
                try {
                  executeWorkspaceCommand({
                    op: "focus-koma",
                    komaId: prevFocusedId,
                    reveal: false,
                  });
                } catch {
                  // Previous Koma may have been removed concurrently.
                }
              }
            }
          }
          return;
      }
    },
    onAuthRequest: (req) => {
      const source = webRegistry.getRawView(req.komaId)?.webContents;
      if (!source) return null;
      return requestSourcePrompt("auth", pendingAuthPrompts, source, {
        host: req.host,
        port: req.port,
        realm: req.realm,
        isProxy: req.isProxy,
      });
    },
    onDisplayMediaSelect: async (req) => {
      const source = req.source;
      if (!source || source.isDestroyed() || !workspaceIsActive()) return null;
      const sources = await desktopCapturer.getSources({
        types: ["screen", "window"],
        thumbnailSize: { width: 320, height: 180 },
      });
      if (sources.length === 0 || source.isDestroyed() || !workspaceIsActive()) return null;
      const choice = await requestSourcePrompt("display-media", pendingMediaPrompts, source, {
        origin: req.origin,
        audioRequested: req.audioRequested,
        sources: sources.map((s) => ({
          id: s.id,
          name: s.name,
          kind: s.id.startsWith("screen:") ? "screen" : "window",
          thumbnailDataUrl: s.thumbnail.isEmpty() ? undefined : s.thumbnail.toDataURL(),
        })),
      });
      if (!choice) return null;
      const picked = sources.find((s) => s.id === choice.sourceId);
      if (!picked) return null;
      return {
        video: picked,
        ...(req.audioRequested && choice.audio ? { audio: "loopback" } : {}),
      };
    },
  });
  webRegistry.attachToSession(browsing, ipcMain);

  const getDefaultBounds = () => {
    const [width, height] = win.getContentSize();
    return {
      x: 0,
      y: 0,
      width: width ?? 1200,
      height: height ?? 760,
      dpiScale: screen.getDisplayMatching(win.getBounds()).scaleFactor,
    };
  };

  reconciler = new WorkspaceReconciler({
    win,
    profileLabel,
    sessionId: session.sessionId,
    native,
    stack,
    webRegistry,
    terminals,
    overview,
    getDefaultBounds,
    getTerminalMetrics: () => terminalMetrics,
    executeCommand: (req) => {
      executeWorkspaceCommand(req);
    },
  });

  const updateWorkspaceMenu = (config: DesktopConfigSnapshot): void => {
    workspaceShortcuts = config.workspaceShortcuts;
    if (isHeadless) return;
    Menu.setApplicationMenu(
      Menu.buildFromTemplate(
        buildApplicationMenuTemplate(workspaceShortcuts, config.actionLabels, runShortcut),
      ),
    );
  };

  const applyDesktopConfig = (cfg: DesktopConfigSnapshot): void => {
    webRegistry.setDefaultZoomFactor(cfg.webZoom);
    webRegistry.bridges.updateVimiumConfig({
      enabled: cfg.vimiumEnabled,
      ignoredHosts: cfg.vimiumIgnoredHosts,
      hintCharacters: cfg.vimiumHintCharacters,
    });
    void overview.setDiskCacheEnabled(cfg.cacheThumbnails);
    terminals.copyOnSelect = cfg.terminalCopyOnSelect;
    terminals.defaultShell = cfg.terminalShell;
    terminals.reloadSettings(resolveDark(cfg));
    updateWorkspaceMenu(cfg);
  };

  function executeWorkspaceCommand(
    req: DesktopCommandRequest,
    source: "main" | "renderer" = "main",
  ): DesktopCommandResult {
    if (isHostAction(req)) {
      return executeHostAction(
        {
          sessionId: session.sessionId,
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
        return { snapshot, terminalLaunches: [] };
      }
    }
    const nativeReq =
      req.op === "resize-focused-koma"
        ? toNativeCommandRequest(
            req,
            usableWidth(getDefaultBounds().width, workspace().config.defaultGap),
          )
        : toNativeCommandRequest(req);
    const result = native.executeDesktopCommand(session.sessionId, nativeReq);
    if (req.op === "reload-config") coordinator.applyConfig(result.snapshot.config);
    for (const launch of result.terminalLaunches) ipcRuntime.launchTerminal(launch);
    const revealFocused =
      req.op === "focus-koma"
        ? req.reveal !== false
        : req.op !== "set-koma-width" &&
          req.op !== "set-input-mode" &&
          req.op !== "update-terminal-cwd" &&
          req.op !== "update-terminal-title" &&
          req.op !== "clear-active-status" &&
          req.op !== "clear-completed-status";
    if (source === "renderer") reconciler.sync(result.snapshot, true, revealFocused);
    else reconciler.scheduleChange(revealFocused);
    return result;
  }

  const workspace = () => native.getDesktopWorkspace(session.sessionId);
  let quitPending = false;
  function requestQuit(event: Electron.Event): void {
    if (shuttingDown || parsed.smoke) return;
    event.preventDefault();
    if (quitPending) return;
    quitPending = true;
    void confirmAndQuit()
      .catch((error: unknown) => console.error("Failed to quit Koma:", error))
      .finally(() => {
        quitPending = false;
      });
  }
  async function confirmAndQuit(): Promise<void> {
    const ids = Array.from(webRegistry.rawViewsMap.keys());
    if (workspaceIsActive() && !(await webRegistry.confirmBeforeUnload(ids))) return;
    if (!session.isPrivate) {
      await saveSessionCookies(browsing).catch(() =>
        console.warn("Could not save session cookies"),
      );
    }
    shutdownApp();
    app.quit();
  }
  app.on("before-quit", requestQuit);
  win.on("close", requestQuit);
  const handler = createDesktopIpcHandler({
    mainWebContents: ui,
    failedWebUrls: webRegistry.failedWebUrls,
    expectedUiUrl,
    expectedStripUrl,
    native,
    sessionId: session.sessionId,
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
      if (!workspaceIsActive()) return { snapshot, terminalLaunches: [] };
      return { snapshot: workspace(), terminalLaunches: [], ...(toast && { toast }) };
    },
    onTerminalSurface: (komaId, action) => terminals.surfaceAction(komaId, action),
    activeStrip: () => stack.active.strip.webContents,
    allStrips: () => stack.layers.map((layer) => layer.strip.webContents),
    executeStripCommand: (req) => {
      const result = executeWorkspaceCommand(req);
      if (result.toast) sendToast(result.toast);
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
      if (delta === null || shuttingDown) return;
      if (workspaceIsActive() && !stack.modal) {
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
      workspaceShortcuts,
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
        if (result.toast) sendToast(result.toast);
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

  win.on("resize", () => {
    stack.resize();
    reconciler.sync(undefined, true, false);
  });

  ipcRuntime = new DesktopIpcRuntime({
    sessionId: session.sessionId,
    profileId: session.profileId,
    socketPath: session.socketPath,
    native,
    terminalNative,
    views: webRegistry.views,
    rawWebViews: webRegistry.rawViewsMap,
    prepareDeferredWeb: (id) => reconciler.prepareDeferredWeb(id),
    webManager: webRegistry.webManager,
    webBridges: webRegistry.bridges,
    terminals,
    openDevToolsKoma: (komaId) => webRegistry.openDevToolsInKoma(komaId),
    getDefaultBounds,
    getInitialTerminalGrid: (komaId) => {
      if (!terminalMetrics) return undefined;
      try {
        const contentBounds = computeWorkspaceContentBounds(workspace(), getDefaultBounds()).get(
          komaId,
        );
        return contentBounds
          ? computeTerminalGrid(contentBounds.width, contentBounds.height, terminalMetrics)
          : undefined;
      } catch {
        return undefined;
      }
    },
    syncWorkspace: () => reconciler.sync(),
    captureTerminalPng: async (komaId) => {
      const frame = terminalNative.terminalCaptureFrame(komaId);
      return await renderTerminalFrameInStrip(frame);
    },
    remoteDebuggingPort: () => {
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
    },
  });

  terminals.defaultShell = session.config.terminalShell;
  terminals.defaultDark = resolveDark(session.config);

  const coordinator = new DesktopLifecycleCoordinator({
    sessionId: session.sessionId,
    native,
    views: webRegistry.views,
    initialConfig: session.config,
    getHostDark: () => nativeTheme.shouldUseDarkColors,
    onFocusWindow: () => {
      if (isHeadless) return;
      if (win.isMinimized()) win.restore();
      win.show();
      win.focus();
    },
    onConfigReloaded: applyDesktopConfig,
    onStateChanged: (revealFocused) => reconciler.publishChange(revealFocused),
    onToast: sendToast,
    onTerminalLaunches: (launches) => {
      for (const launch of launches) ipcRuntime.launchTerminal(launch);
    },
    onTerminalRequests: (reqs) => ipcRuntime.handleTerminalRequests(reqs),
    onWebRequests: (reqs) => ipcRuntime.handleWebRequests(reqs),
    onShutdown: () => {
      dialogs.dispose();
      clearPendingPrompts();
      ipcRuntime.dispose();
      terminals.disposeAll();
    },
  });
  activeCoordinator = coordinator;

  applyDesktopConfig(session.config);
  const initialWorkspace = workspace();
  const validOverviewKomaIds = new Set<KomaId>();
  for (const sheet of initialWorkspace.sheets) {
    for (const koma of sheet.komas) validOverviewKomaIds.add(koma.id);
  }
  for (const koma of initialWorkspace.drawer) validOverviewKomaIds.add(koma.id);
  overview.restoreFromDisk(validOverviewKomaIds);
  ipcRuntime.restoreTerminals(session.restoredTerminals);
  await stack.load();
  reconciler.sync();
  if (!isHeadless && session.warnings.length > 0) {
    sendToast(session.warnings.join("\n"));
  }

  openExternalUrlHandler = (url) => {
    if (!isHeadless) {
      if (win.isMinimized()) win.restore();
      win.show();
      win.focus();
    }
    executeWorkspaceCommand({ op: "create-koma", kind: "web", target: url, focus: true });
  };
  for (const url of pendingOpenUrls.splice(0)) {
    openExternalUrlHandler(url);
  }

  terminalPollTimer = setInterval(() => {
    coordinator.pollOnce();
    for (const [id, { frame }] of terminals.pollAll(true)) {
      if (frame && !ui.isDestroyed()) {
        const layer = stack.layers.find((l) => l.contentBoundsByKomaId.has(id));
        layer?.strip.webContents.send(`${DESKTOP_IPC_CHANNEL}:terminal-frame`, id, frame);
      }
    }
  }, 8);

  if (parsed.smoke) {
    const { runSmokeViewIsolationCheck } = await import("../../test/smoke-verify.js");
    await runSmokeViewIsolationCheck(webRegistry);
  }

  const onNativeThemeUpdated = () => {
    if (coordinator.getConfig().themeAppearance === "system") {
      const reloaded = coordinator.reloadConfig();
      if (reloaded.ok) reconciler.publishChange(false);
    }
  };
  nativeTheme.on("updated", onNativeThemeUpdated);
  win.on("closed", () => nativeTheme.off("updated", onNativeThemeUpdated));

  const pieMenuOverlay = await createElectronPieMenuOverlay({
    win,
    ipcMain,
    WebContentsViewCtor: WebContentsView,
    preloadPath: localPreloadPath(),
    htmlPath: pieMenuUiPath(),
    htmlUrl: pieMenuUiUrl(),
    onPick: (requestId, keyPath) => {
      if (!activePieMenu?.pick(requestId, keyPath)) {
        activeTerminalPieMenu?.pick(requestId, keyPath);
      }
    },
    onCancel: (requestId, reason) => {
      if (!activePieMenu?.cancel(requestId, reason)) {
        activeTerminalPieMenu?.cancel(requestId, reason);
      }
    },
  });
  activePieMenu = new WebPieMenuController(pieMenuOverlay, {
    webManager: webRegistry.webManager,
    writeClipboard: (text) => clipboard.writeText(text),
    openExternalUrl: (url) => {
      void shell.openExternal(url).catch(() => {});
    },
    inspectInKoma: (komaId, x, y) => {
      webRegistry.openDevToolsInKoma(komaId, { x, y });
    },
    focusKoma: (komaId) => {
      try {
        executeWorkspaceCommand({ op: "focus-koma", komaId, reveal: false });
      } catch {
        // Ignore if KomaId is not in Rust state.
      }
    },
    closeKoma: (komaId) => {
      try {
        executeWorkspaceCommand({ op: "close-koma", komaId });
      } catch {
        // Ignore if KomaId is not in Rust state.
      }
    },
    openWebKoma: (url, label) => {
      try {
        executeWorkspaceCommand({
          op: "create-koma",
          kind: "web",
          target: url,
          ...(label ? { label } : {}),
        });
      } catch {
        // Ignore if session is shutting down.
      }
    },
    getWindowBounds: () => {
      const [width, height] = win.getContentSize();
      return { x: 0, y: 0, width: width ?? 1200, height: height ?? 760 };
    },
  });
  activeTerminalPieMenu = new TerminalPieMenuController(pieMenuOverlay, {
    writeClipboard: (text) => clipboard.writeText(text),
    readClipboard: () => clipboard.readText(),
    pasteTerminal: (komaId, text) => {
      try {
        terminals.pasteText(komaId, text);
      } catch {
        // Ignore if terminal was closed.
      }
    },
    clearTerminal: (komaId) => {
      try {
        terminals.clearScreen(komaId);
      } catch {
        // Ignore if terminal was closed.
      }
    },
    openExternalUrl: (url) => {
      void shell.openExternal(url).catch(() => {});
    },
    searchSelection: (komaId, text) => {
      try {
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
      } catch {
        // Ignore if session is shutting down.
      }
    },
    focusKoma: (komaId) => {
      try {
        executeWorkspaceCommand({ op: "focus-koma", komaId, reveal: false });
      } catch {
        // Ignore if KomaId is not in Rust state.
      }
    },
    focusTerminalSurface: () => {
      stack.active.strip.webContents.focus();
    },
    closeKoma: (komaId) => {
      try {
        executeWorkspaceCommand({ op: "close-koma", komaId });
      } catch {
        // Ignore if KomaId is not in Rust state.
      }
    },
    duplicateKoma: (komaId) => {
      try {
        executeWorkspaceCommand({ op: "focus-koma", komaId, reveal: false });
        executeWorkspaceCommand({ op: "duplicate-focused-koma" });
      } catch {
        // Ignore if session is shutting down.
      }
    },
    getWindowBounds: () => {
      const [width, height] = win.getContentSize();
      return { x: 0, y: 0, width: width ?? 1200, height: height ?? 760 };
    },
  });
  win.on("focus", () => reconciler.sync(undefined, false));
  win.on("blur", () => {
    activePieMenu?.cancel(undefined, "blur");
    activeTerminalPieMenu?.cancel(undefined, "blur");
    reconciler.sync(undefined, false);
  });
  win.on("resize", () => {
    activePieMenu?.cancel(undefined, "blur");
    activeTerminalPieMenu?.cancel(undefined, "blur");
  });

  if (parsed.smoke) {
    if (!smokeTempDir) throw new Error("Missing smoke directory");
    const { runSmokeEndToEnd } = await import("../../test/smoke-verify.js");
    await runSmokeEndToEnd({
      tempDir: smokeTempDir,
      win,
      stack,
      webRegistry,
      terminals,
      reconciler,
      executeCommand: (req) => executeWorkspaceCommand(req),
    });
    win.close();
    shutdownApp();
    app.quit();
  }
}

if (sessionOutcome.kind === "started") {
  void app.whenReady().then(() =>
    bootstrap().catch((err: unknown) => {
      if (shuttingDown) return;
      console.error("Failed to start Koma Desktop:", err);
      shutdownApp();
      app.exit(1);
    }),
  );
}
