import {
  app,
  clipboard,
  dialog,
  shell,
  type BrowserWindow,
  type IpcMain,
  type Session,
  type View,
  type WebContents,
  WebContentsView,
  webContents,
} from "electron";

import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { WebPromptUI } from "../../platform/ipc.js";
import {
  KomaId,
  type DesktopCommandRequest,
  type DesktopConfigSnapshot,
} from "../../shared/contract.js";
import {
  createIsolatedWebView,
  sheetContainer,
  wrapWebContentsView,
} from "../../platform/window.js";
import type { SheetStack } from "../sheet/sheet-stack.main.js";
import { ViewLifecycleManager } from "../workspace/lifecycle.main.js";
import {
  WebBridgeManager,
  routeWebNavEvent,
  type WebNavEvent,
  type WebNavUiActionKind,
} from "./web-bridges.main.js";
import {
  WebPermissionManager,
  type AuthCredentials,
  type AuthPromptRequest,
  type DisplayMediaPromptRequest,
  type DownloadUpdateEvent,
} from "./web-permissions.main.js";
import {
  DevToolsKomaController,
  WebKomaManager,
  formatAcceptLanguage,
  canFollowPageLink,
  isExternalAppUrl,
  stripElectronUserAgent,
  type WebContextMenuEvent,
} from "./web-koma-manager.main.js";

const acceptLanguageSessions = new WeakSet<Session>();

export interface WebKomaRegistryOptions {
  win: BrowserWindow;
  stack: SheetStack;
  partition: string;
  profileKey: string;
  stateDir: string | undefined;
  isPrivate: boolean;
  config: DesktopConfigSnapshot;
  resolveWebUrl: (input: string) => string;
  routeWorkspaceInput: (event: Electron.Event, input: Electron.Input) => void;
  onCreateChildKoma: (openerKomaId: string, url: string, foreground: boolean) => string;
  onCreateDevToolsKoma?: ((targetKomaId: string, label: string) => string) | undefined;
  onUrlCommitted: (komaId: string, url: string) => void;
  onLoadErrorChanged: () => void;
  onSnapshotInvalidated: (
    komaId: string,
    reason: "navigation" | "spa-navigation" | "disposed",
  ) => void;
  onContextMenu: (event: WebContextMenuEvent) => void;
  onFocusKoma: (komaId: string) => void;
  onNotification: (komaId: string, title: string, body: string) => void;
  onViewClosed: (komaId: string) => void;
  onExecuteCommand?: ((req: DesktopCommandRequest) => void) | undefined;
  onWebNavUiAction?: ((action: WebNavUiActionKind, event: WebNavEvent) => void) | undefined;
  onToast?: ((message: string) => void) | undefined;
  onScrollStrip?: ((delta: number) => void) | undefined;
  onAuthRequest?:
    | ((req: AuthPromptRequest) => Promise<AuthCredentials | null> | AuthCredentials | null)
    | undefined;
  onDisplayMediaSelect?:
    | ((req: DisplayMediaPromptRequest) => Promise<Electron.Streams | null>)
    | undefined;
  requestDialog?:
    | ((
        prompt: Omit<WebPromptUI, "requestId">,
        sources: readonly WebContents[],
      ) => Promise<boolean | null>)
    | undefined;
  onDownloadUpdate: (ev: DownloadUpdateEvent, cancel?: () => void) => void;
  attachPrompt: (wc: Electron.WebContents) => void;
}

function pageOrigin(url: string): string {
  const origin = URL.parse(url)?.origin;
  return origin && origin !== "null" ? origin : "This page";
}

// Chromium's close() can destroy a clean page before another page chooses Stay.
// Probe the whole group first, using BeforeUnloadEvent so Chromium handles legacy returns.
async function preventsUnload(frame: Electron.WebFrameMain): Promise<boolean> {
  if (frame.isDestroyed() || frame.detached) return false;
  try {
    const prevented = await frame.executeJavaScript(`(() => {
      const event = document.createEvent("BeforeUnloadEvent");
      event.initEvent("beforeunload", false, true);
      window.dispatchEvent(event);
      return event.defaultPrevented || event.returnValue !== "";
    })()`);
    return prevented === true;
  } catch {
    // A failed probe on a live frame is not permission to discard it.
    return !frame.isDestroyed() && !frame.detached;
  }
}

async function offerCancel(win: BrowserWindow, signal: AbortSignal): Promise<null> {
  // Wait extends the same probe. Never redispatch beforeunload or stack prompts.
  /* oxlint-disable no-await-in-loop */
  while (!signal.aborted) {
    await delay(5000, undefined, { signal });
    const { response } = await dialog.showMessageBox(win, {
      signal,
      type: "question",
      message: "A page is taking a long time to respond.",
      buttons: ["Wait", "Cancel Close"],
      defaultId: 0,
      cancelId: 1,
    });
    if (response !== 0) break;
  }
  /* oxlint-enable no-await-in-loop */
  return null;
}

/**
 * Single owner of Web Koma resources (WebContentsView, navigation, bridges, permissions, lifecycle).
 */
export class WebKomaRegistry {
  readonly failedWebUrls = new Map<string, string>();
  private readonly rawWebViews = new Map<string, WebContentsView>();
  private readonly closingViews = new Map<string, boolean>();
  private readonly pendingChildViews = new Map<string, WebContentsView>();
  readonly permissions: WebPermissionManager;
  readonly bridges: WebBridgeManager;
  readonly webManager: WebKomaManager;
  readonly views: ViewLifecycleManager;
  private readonly devTools: DevToolsKomaController;
  private readonly hasDevToolsKomaFactory: boolean;
  private readonly win: BrowserWindow;
  private readonly requestDialog: WebKomaRegistryOptions["requestDialog"];

  constructor(options: WebKomaRegistryOptions) {
    const { win, stack, partition, config } = options;
    this.win = win;
    this.requestDialog = options.requestDialog;
    this.hasDevToolsKomaFactory = Boolean(options.onCreateDevToolsKoma);

    this.permissions = new WebPermissionManager({
      stateDir: options.stateDir,
      isPrivate: options.isPrivate,
      sourceForFrame: (frame) => webContents.fromFrame(frame),
      // will-prevent-unload must be answered synchronously. Let Chromium continue
      // the original navigation rather than replaying a history move or POST.
      onBeforeUnload: (_komaId, url) =>
        dialog.showMessageBoxSync(win, {
          type: "question",
          buttons: ["Leave", "Stay"],
          defaultId: 1,
          cancelId: 1,
          title: "Leave page?",
          message: "Changes you made may not be saved.",
          detail: pageOrigin(url),
        }) === 0,
      onPrompt: async ({ origin, permission, kinds, source }) => {
        const labels: Record<string, string> = {
          camera: "camera",
          microphone: "microphone",
          geolocation: "location",
          desktopCapture: "screen sharing",
          localNetwork: "local network",
          loopbackNetwork: "apps on this device",
        };
        const label = kinds.includes("other")
          ? permission
          : kinds.map((kind) => labels[kind] ?? kind).join(", ");
        if (this.requestDialog) {
          if (!source) return null;
          return this.requestDialog(
            {
              kind: "permission",
              origin: origin || "This site",
              message: `Requests access to ${label}.`,
            },
            [source],
          );
        }
        const result = await dialog.showMessageBox(win, {
          type: "question",
          buttons: ["Allow", "Deny"],
          defaultId: 1,
          cancelId: 1,
          title: "Permission request",
          message: `${origin || "This site"} requests access to ${label}.`,
        });
        return result.response === 0;
      },
      onDownloadRequest: (info) => {
        const chosen = dialog.showSaveDialogSync(win, {
          defaultPath: join(app.getPath("downloads"), info.filename || "download"),
        });
        return chosen || null;
      },
      onDownloadUpdate: options.onDownloadUpdate,
      onAuthRequest: options.onAuthRequest,
      onDisplayMediaSelect: options.onDisplayMediaSelect,
    });

    this.bridges = new WebBridgeManager({
      profileKey: options.profileKey,
      vimium: {
        enabled: config.vimiumEnabled,
        ignoredHosts: config.vimiumIgnoredHosts,
        hintCharacters: config.vimiumHintCharacters,
      },
      onNotification: (note) => options.onNotification(note.komaId, note.title, note.body),
      onAltScroll: (delta) => options.onScrollStrip?.(delta),
      onWebNav: (ev) => {
        const source = this.rawWebViews.get(ev.komaId)?.webContents;
        if (!source || source.isDestroyed()) return;
        const canOpen = (url: string) => canFollowPageLink(url, source.getURL());
        routeWebNavEvent(ev, {
          resolveWebUrl: options.resolveWebUrl,
          createWebKoma: (openerKomaId, url, foreground) => {
            if (!canOpen(url)) return;
            try {
              options.onCreateChildKoma(openerKomaId, url, foreground);
            } catch (err: unknown) {
              options.onToast?.(err instanceof Error ? err.message : String(err));
            }
          },
          navigateWebKoma: (komaId, url) => {
            if (!canOpen(url) && !isExternalAppUrl(url)) return;
            void this.webManager.navigate(komaId, url).catch((err: unknown) => {
              options.onToast?.(err instanceof Error ? err.message : String(err));
            });
          },
          closeKoma: (komaId) => {
            options.onExecuteCommand?.({
              op: "close-koma",
              komaId: KomaId(komaId),
              preferLeft: false,
            });
          },
          reopenClosedKoma: () => {
            options.onExecuteCommand?.({ op: "reopen-closed-koma" });
          },
          duplicateFocusedKoma: () => {
            options.onExecuteCommand?.({ op: "duplicate-focused-koma" });
          },
          focusRelativeKoma: (delta) => {
            options.onExecuteCommand?.({ op: "focus-relative-koma", delta });
          },
          toggleOverview: () => {
            options.onExecuteCommand?.({ op: "toggle-overview" });
          },
          copyText: (text) => clipboard.writeText(text),
          readClipboardText: () => clipboard.readText(),
          toast: (message) => options.onToast?.(message),
          onUiAction: options.onWebNavUiAction,
        });
      },
      onKomaApi: (ev) => {
        if (ev.kind === "focus-koma") {
          options.onFocusKoma(ev.targetKomaId);
        } else if (ev.kind === "show-toast") {
          options.onToast?.(ev.message);
        }
      },
    });

    this.webManager = new WebKomaManager({
      defaultZoomFactor: config.webZoom,
      createChildView: (openerKomaId, url, foreground, createOptions) => {
        const komaId = options.onCreateChildKoma(openerKomaId, url, foreground);
        const rawChild = createIsolatedWebView(partition, createOptions);
        return { komaId, view: rawChild };
      },
      onUrlCommitted: options.onUrlCommitted,
      onStateChange: ({ komaId, lastError }) => {
        if (lastError) {
          this.failedWebUrls.set(komaId, lastError.validatedURL);
        } else if (!this.failedWebUrls.delete(komaId)) {
          return;
        }
        options.onLoadErrorChanged();
      },
      onSnapshotInvalidated: options.onSnapshotInvalidated,
      onChildWindowCreated: (event) => {
        if (!(event.view instanceof WebContentsView)) {
          throw new Error("Child Web Koma requires an Electron WebContentsView");
        }
        this.pendingChildViews.set(event.komaId, event.view);
        this.views.createView(event.komaId, event.url);
      },
      onContextMenu: options.onContextMenu,
      onExternalUrl: (komaId, url) => {
        const lower = url.toLowerCase();
        if (lower.startsWith("mailto:") || lower.startsWith("tel:")) {
          void shell
            .openExternal(url)
            .catch(() => options.onToast?.("Could not open external app"));
        } else if (isExternalAppUrl(url)) {
          const source = this.rawWebViews.get(komaId)?.webContents;
          if (!source || source.isDestroyed()) return;
          const sourceUrl = source.getURL();
          const origin = URL.canParse(sourceUrl) ? new URL(sourceUrl).origin : "";
          const protocol = new URL(url).protocol;
          const reqOrigin = origin && origin !== "null" ? origin : "Web page";
          const confirm = this.requestDialog
            ? this.requestDialog(
                {
                  kind: "external-url",
                  origin: reqOrigin,
                  message: `Open the external app for ${protocol}?`,
                },
                [source],
              )
            : dialog
                .showMessageBox(win, {
                  type: "question",
                  message: `Open the external app for ${protocol}?`,
                  detail:
                    origin && origin !== "null"
                      ? `Requested by ${origin}`
                      : "Requested by a web page",
                  buttons: ["Open", "Cancel"],
                  defaultId: 1,
                  cancelId: 1,
                })
                .then(({ response }) => response === 0);
          void confirm
            .then((allowed) => (allowed ? shell.openExternal(url) : undefined))
            .catch(() => options.onToast?.("Could not open external app"));
        } else {
          options.onToast?.("Invalid URL or unsupported protocol");
        }
      },
    });

    this.devTools = new DevToolsKomaController({
      getWebContents: (komaId) => this.rawWebViews.get(komaId)?.webContents,
      getTargetLabel: (komaId) => {
        const state = this.webManager.getState(komaId);
        return state?.title || state?.url || "";
      },
      createDevToolsKoma: (targetKomaId, label) => {
        if (!options.onCreateDevToolsKoma) {
          throw new Error("DevTools Koma factory not configured");
        }
        return options.onCreateDevToolsKoma(targetKomaId, label);
      },
      ensureView: (komaId) => this.ensureView(komaId, "about:blank"),
      markDevToolsView: (komaId) => this.webManager.markDevToolsView(komaId),
      focusKoma: (komaId) => options.onFocusKoma(komaId),
      closeKoma: (komaId) => {
        options.onExecuteCommand?.({
          op: "close-koma",
          komaId: KomaId(komaId),
          preferLeft: false,
        });
      },
    });

    this.views = new ViewLifecycleManager({
      partition,
      container: sheetContainer(stack),
      onViewClosed: (komaId) => {
        this.devTools.handleViewClosed(komaId);
        this.closingViews.delete(komaId);
        this.rawWebViews.delete(komaId);
        this.failedWebUrls.delete(komaId);
        this.pendingChildViews.delete(komaId);
        this.webManager.unregisterView(komaId);
        this.bridges.unregisterView(komaId);
        options.onViewClosed(komaId);
      },
      createView: (komaId, viewPartition, url) => {
        const pending = this.pendingChildViews.get(komaId);
        this.pendingChildViews.delete(komaId);
        const raw = pending ?? createIsolatedWebView(viewPartition);
        this.rawWebViews.set(komaId, raw);
        raw.webContents.once("destroyed", () => {
          if (this.rawWebViews.get(komaId) !== raw) return;
          const preferLeft = this.closingViews.get(komaId);
          if (preferLeft === undefined && !pending) return;
          this.views.closeView(komaId);
          options.onExecuteCommand?.({
            op: "close-koma",
            komaId: KomaId(komaId),
            preferLeft: preferLeft ?? true,
          });
        });
        if (!pending) this.webManager.registerView(komaId, raw, { initialUrl: url });
        raw.webContents.on("did-start-loading", () => stack.setWebLoading(komaId, true));
        raw.webContents.on("did-stop-loading", () => stack.setWebLoading(komaId, false));
        raw.webContents.on("devtools-closed", () => this.devTools.handleDevToolsClosed(komaId));
        raw.webContents.on("before-input-event", options.routeWorkspaceInput);
        this.permissions.attachToWebContents(raw.webContents, komaId);
        options.attachPrompt(raw.webContents);
        this.bridges.attachToWebContents(raw.webContents, komaId, url);
        raw.webContents.on("focus", () => {
          if (this.views.getSnapshot(komaId)?.visibility === "visible") {
            options.onFocusKoma(komaId);
          }
        });
        if (!pending && url && url !== "about:blank") {
          void raw.webContents.loadURL(url).catch(() => {});
        }
        return wrapWebContentsView(raw);
      },
    });
  }

  attachToSession(browsingSession: Session, ipcMain: IpcMain): void {
    this.permissions.attachToSession(browsingSession);
    this.bridges.attachDocumentStart(browsingSession, ipcMain);
    if (!acceptLanguageSessions.has(browsingSession)) {
      acceptLanguageSessions.add(browsingSession);
      const browserUa = stripElectronUserAgent(browsingSession.getUserAgent());
      if (browserUa) {
        browsingSession.setUserAgent(browserUa);
      }
      const preferred =
        typeof app.getPreferredSystemLanguages === "function"
          ? formatAcceptLanguage(app.getPreferredSystemLanguages())
          : "";
      if (preferred) {
        browsingSession.webRequest.onBeforeSendHeaders((details, callback) => {
          const requestHeaders = { ...details.requestHeaders };
          const hasExplicit = Object.keys(requestHeaders).some(
            (key) => key.toLowerCase() === "accept-language",
          );
          if (!hasExplicit) {
            requestHeaders["Accept-Language"] = preferred;
          }
          callback({ requestHeaders });
        });
      }
    }
  }

  setDefaultZoomFactor(zoom: number): void {
    this.webManager.setDefaultZoomFactor(zoom);
  }

  openDevToolsInKoma(targetKomaId: string, inspectPoint?: { x: number; y: number }): string | null {
    if (!this.hasDevToolsKomaFactory) {
      if (inspectPoint) {
        this.rawWebViews
          .get(targetKomaId)
          ?.webContents.inspectElement(Math.round(inspectPoint.x), Math.round(inspectPoint.y));
      }
      this.webManager.openDevTools(targetKomaId);
      return null;
    }
    return this.devTools.open(targetKomaId, inspectPoint);
  }

  toggleDevToolsInKoma(targetKomaId: string): boolean {
    if (!this.hasDevToolsKomaFactory) {
      return this.webManager.toggleDevTools(targetKomaId);
    }
    return this.devTools.toggle(targetKomaId);
  }

  requestClose(komaId: string, preferLeft = false): boolean {
    const wc = this.rawWebViews.get(komaId)?.webContents;
    if (!wc || wc.isDestroyed() || this.devTools.isDevToolsKoma(komaId)) return false;
    if (!this.closingViews.has(komaId)) {
      this.closingViews.set(komaId, preferLeft);
      void this.confirmBeforeUnload([komaId])
        .then((allowed) => {
          if (!allowed) {
            this.closingViews.delete(komaId);
            return undefined;
          }
          const current = this.rawWebViews.get(komaId)?.webContents;
          if (current && !current.isDestroyed()) {
            // Confirm already ran in Koma's modal; bypass Chromium's sync prompt.
            current.close({ waitForBeforeUnload: false });
          } else {
            this.closingViews.delete(komaId);
          }
          return undefined;
        })
        .catch(() => {
          this.closingViews.delete(komaId);
        });
    }
    return true;
  }

  async confirmBeforeUnload(komaIds: readonly string[]): Promise<boolean> {
    const checks = komaIds.map(async (komaId) => {
      const wc = this.rawWebViews.get(komaId)?.webContents;
      if (!wc || wc.isDestroyed() || this.devTools.isDevToolsKoma(komaId)) return null;
      const results = await Promise.all(wc.mainFrame.framesInSubtree.map(preventsUnload));
      if (wc.isDestroyed() || !results.includes(true)) return null;
      return { origin: pageOrigin(wc.getURL()), source: wc };
    });
    const controller = new AbortController();
    const results = await Promise.race([
      Promise.all(checks),
      offerCancel(this.win, controller.signal),
    ]).finally(() => controller.abort());
    if (!results) return false;
    const dirty = results.filter((result) => result !== null);
    const dirtyOrigins = dirty.map(({ origin }) => origin);
    if (dirtyOrigins.length === 0) return true;
    if (this.requestDialog) {
      return (
        (await this.requestDialog(
          {
            kind: "beforeunload",
            origin: dirtyOrigins.join(", "),
            message: "Changes you made may not be saved.",
          },
          dirty.map(({ source }) => source),
        )) === true
      );
    }
    const res = await dialog.showMessageBox(this.win, {
      type: "question",
      buttons: ["Leave", "Stay"],
      defaultId: 1,
      cancelId: 1,
      title:
        dirtyOrigins.length === 1 ? "Leave page?" : `Leave ${String(dirtyOrigins.length)} pages?`,
      message: "Changes you made may not be saved.",
      detail: dirtyOrigins.join("\n"),
    });
    return res.response === 0;
  }

  getRawView(komaId: string): WebContentsView | undefined {
    return this.rawWebViews.get(komaId);
  }

  hasRawView(komaId: string): boolean {
    return this.rawWebViews.has(komaId);
  }

  get rawViewsMap(): Map<string, WebContentsView> {
    return this.rawWebViews;
  }

  ensureView(komaId: string, url: string): void {
    if (!this.views.getSnapshot(komaId)) {
      this.views.createView(komaId, url || "about:blank");
    }
  }

  reparentToActiveLayer(oldGroup: View, nextGroup: View, activeFrameIds: Iterable<string>): void {
    for (const id of activeFrameIds) {
      const view = this.rawWebViews.get(id);
      if (view && oldGroup.children.includes(view)) {
        oldGroup.removeChildView(view);
        nextGroup.addChildView(view);
      }
    }
  }
}
