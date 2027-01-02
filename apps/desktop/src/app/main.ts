import { createCommandExecutor } from "./execute-command.main.js";
import { attachDesktopIpc } from "./desktop-ipc.main.js";
import { attachPieMenu } from "../features/pie-menu/attach.main.js";
import { remoteDebuggingPort } from "../features/profile/debug-port.main.js";
import { attachTerminalStrip } from "../features/terminal/strip-ipc.main.js";
import { terminalWorkspaceEvents } from "../features/terminal/workspace-events.main.js";
import { attachSourcePrompts } from "../features/web/source-prompts.main.js";
import { webWorkspaceEvents } from "../features/web/workspace-events.main.js";
import { createWorkspaceCapture } from "../features/overview/workspace-capture.main.js";
import { attachWorkspaceInput } from "../features/workspace/input.main.js";
import type { WorkspaceActions } from "../features/workspace/actions.main.js";
import {
  app,
  clipboard,
  ipcMain,
  nativeImage,
  nativeTheme,
  screen,
  session as electronSession,
  shell,
} from "electron";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DesktopIpcRuntime } from "../features/profile/desktop-ipc-runtime.main.js";
import {
  applyElectronProfilePaths,
  parseStartupArgs,
  startProfileSession,
  type ParsedStartupArgs,
  type ProfileSessionOutcome,
} from "../features/profile/profile.main.js";
import { SheetStack } from "../features/sheet/sheet-stack.main.js";
import { TerminalManager } from "../features/terminal/terminal-manager.main.js";
import { restoreSessionCookies, saveSessionCookies } from "../features/web/session-cookies.main.js";
import { attachToastStack } from "../features/overlays/toast-stack.main.js";
import { attachWebDialogs } from "../features/web/dialogs.main.js";
import { WebKomaRegistry } from "../features/web/web-koma-registry.main.js";
import {
  dispatchWorkspaceShortcut,
  resolveWebUrl,
} from "../features/workspace/host-actions.main.js";
import { DesktopLifecycleCoordinator } from "../features/workspace/lifecycle.main.js";
import {
  WorkspaceReconciler,
  formatProfileLabel,
  formatWindowTitle,
} from "../features/workspace/reconciler.main.js";
import { type WorkspaceShortcutMatch } from "../features/workspace/shortcuts.main.js";
import { loadNativeBridge, loadTerminalBridge } from "../platform/native.js";
import { overlayUiUrl, resolveDesktopAssetPath } from "../platform/paths.js";
import { monitorProcesses } from "./process-monitor.main.js";
import { createMainWindow } from "../platform/window.js";
import { type DesktopConfigSnapshot } from "../platform/contract.js";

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

let disposeDesktop: (() => void) | undefined;
let shuttingDown = false;

function shutdownApp(): void {
  if (shuttingDown) return;
  shuttingDown = true;
  native.uninstallAltScrollMonitor();
  disposeDesktop?.();
  disposeDesktop = undefined;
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

  if (process.platform === "win32") {
    app.setAppUserModelId("dev.nekonata.koma");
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
  const stack = new SheetStack(win, () => reconciler.sync(undefined, false));
  const ui = stack.overlay.webContents;
  const workspaceIsActive = () => !shuttingDown && !win.isDestroyed() && !ui.isDestroyed();
  const { showToast: sendToast, onDownloadUpdate } = attachToastStack(win, ui, expectedUiUrl);
  const workspace = () => native.getDesktopWorkspace(session.sessionId);
  const actions: WorkspaceActions = {
    workspace,
    workspaceIsActive,
    sendToast,
    executeWorkspaceCommand: (req, source) => executeWorkspaceCommand(req, source),
  };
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

  let pieMenu: Awaited<ReturnType<typeof attachPieMenu>> | undefined;
  let pollTimer: ReturnType<typeof setInterval> | undefined;
  const terminalNative = loadTerminalBridge();
  const terminals = new TerminalManager({
    native: terminalNative,
    clipboard,
    openExternal: (url) => {
      void shell.openExternal(url).catch(() => {});
    },
    defaultZoom: 1.0,
    events: {
      ...terminalWorkspaceEvents(actions),
      onContextMenu: (event) => pieMenu?.openTerminal(event),
    },
  });
  const terminalStrip = attachTerminalStrip(
    win,
    stack,
    terminals,
    workspaceIsActive,
    workspace,
    getDefaultBounds,
  );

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
        cancelWebMenu: () => pieMenu?.cancelWeb(),
        executeCommand: (req) => {
          const result = executeWorkspaceCommand(req);
          if (result.status === "error") sendToast(result.error);
          else if (result.toast) sendToast(result.toast);
        },
      },
      action,
    );
  const { routeWorkspaceInput, updateWorkspaceMenu, getShortcuts } = attachWorkspaceInput(
    win,
    stack,
    workspaceIsActive,
    session.config,
    isHeadless,
    runShortcut,
  );

  const dialogs = attachWebDialogs(win, ui, expectedUiUrl);
  const prompts = attachSourcePrompts(
    win,
    ui,
    expectedUiUrl,
    workspaceIsActive,
    (id) => webRegistry.getRawView(id)?.webContents,
  );
  const webRegistry: WebKomaRegistry = new WebKomaRegistry({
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
    ...prompts.handlers,
    ...webWorkspaceEvents(win, ui, actions),
    onLoadErrorChanged: () => reconciler.scheduleChange(false),
    onUrlCommitted: (komaId, url) => {
      if (!workspaceIsActive()) return;
      if (native.updateDesktopWebUrl(session.sessionId, komaId, url)) {
        reconciler.scheduleChange();
      }
    },
    onSnapshotInvalidated: (komaId, reason) => overview.invalidate(komaId, reason),
    onContextMenu: (event) => pieMenu?.openWeb(event),
    onFocusKoma: (komaId) => reconciler.focusWorkspaceKoma(komaId),
    onViewClosed: (komaId) => {
      ipcRuntime.cancelForKoma(komaId, `Koma closed: ${komaId}`);
    },
    onScrollStrip: (delta) => stack.scroll(delta),
  });
  webRegistry.attachToSession(browsing, ipcMain);

  const {
    overview,
    captureView,
    restore: restoreOverview,
  } = createWorkspaceCapture(
    stack,
    webRegistry,
    () => reconciler.sync(),
    session.isPrivate || parsed.smoke ? undefined : session.stateDir,
    session.config.cacheThumbnails,
  );
  const reconciler = new WorkspaceReconciler({
    win,
    profileLabel,
    sessionId: session.sessionId,
    native,
    stack,
    webRegistry,
    terminals,
    overview,
    getDefaultBounds,
    getTerminalMetrics: terminalStrip.getTerminalMetrics,
    executeCommand: (req) => {
      executeWorkspaceCommand(req);
    },
  });
  const executeWorkspaceCommand = createCommandExecutor({
    sessionId: session.sessionId,
    native,
    terminalNative,
    webRegistry,
    reconciler,
    getDefaultBounds,
    applyConfig: (cfg) => coordinator.applyConfig(cfg),
    launchTerminal: (launch) => ipcRuntime.launchTerminal(launch),
  });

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
  attachDesktopIpc(
    {
      win,
      stack,
      native,
      sessionId: session.sessionId,
      overview,
      terminals,
      webRegistry,
      reconciler,
      captureView,
      getShortcuts,
    },
    actions,
  );
  win.on("resize", () => {
    stack.resize();
    reconciler.sync(undefined, true, false);
  });

  const ipcRuntime = new DesktopIpcRuntime({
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
    getInitialTerminalGrid: terminalStrip.getInitialTerminalGrid,
    syncWorkspace: () => reconciler.sync(),
    captureTerminalPng: async (komaId) => {
      const frame = terminalNative.terminalCaptureFrame(komaId);
      return await terminalStrip.renderTerminalFrameInStrip(frame);
    },
    remoteDebuggingPort,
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
      prompts.dispose();
      terminalStrip.dispose();
      ipcRuntime.dispose();
      terminals.disposeAll();
    },
  });
  disposeDesktop = () => {
    clearInterval(pollTimer);
    pieMenu?.dispose();
    pieMenu = undefined;
    coordinator.shutdown();
  };

  applyDesktopConfig(session.config);
  restoreOverview(workspace());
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

  pollTimer = setInterval(() => {
    coordinator.pollOnce();
    terminalStrip.pollFrames();
  }, 8);

  if (parsed.smoke) {
    const { runSmokeViewIsolationCheck } = await import("../../test/smoke/web-isolation.js");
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

  pieMenu = await attachPieMenu(win, stack, webRegistry, terminals, actions);
  win.on("focus", () => reconciler.sync(undefined, false));
  win.on("blur", () => reconciler.sync(undefined, false));

  if (parsed.smoke) {
    if (!smokeTempDir) throw new Error("Missing smoke directory");
    const { runSmokeEndToEnd } = await import("../../test/smoke/smoke-verify.js");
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
