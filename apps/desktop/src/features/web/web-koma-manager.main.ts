import { validateIpcRequest } from "../../shared/contract.js";
import type { ViewBounds } from "../workspace/lifecycle.main.js";
import { isLocalHtmlUrl } from "./web-bridges.main.js";

const MIN_ZOOM_FACTOR = 0.25;
const MAX_ZOOM_FACTOR = 5.0;
const DEFAULT_ZOOM_FACTOR = 1.0;
const ZOOM_STEP = 0.1;

const SUPPORTED_SCHEMES = new Set(["http:", "https:", "about:", "data:", "blob:", "view-source:"]);

export type WebErrorKind = "connection-refused" | "tls-handshake" | "other";

interface WebLoadError {
  errorCode: number;
  errorDescription: string;
  validatedURL: string;
  kind: WebErrorKind;
}

interface WebFindState {
  text: string;
  activeMatchOrdinal: number;
  matches: number;
  finalUpdate: boolean;
}

export interface WebKomaState {
  komaId: string;
  url: string;
  title: string;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  zoomFactor: number;
  lastError: WebLoadError | null;
  findState: WebFindState | null;
  devToolsOpen: boolean;
  openerKomaId?: string;
}

interface WebNavigationHistoryLike {
  canGoBack(): boolean;
  canGoForward(): boolean;
  goBack(): void;
  goForward(): void;
}

export interface WindowOpenDetailsLike {
  url: string;
  frameName: string;
  features: string;
  disposition: "default" | "foreground-tab" | "background-tab" | "new-window" | "other";
}

type WindowOpenResponse<Child> = Omit<Electron.WindowOpenHandlerResponse, "createWindow"> & {
  createWindow?: (options: Electron.BrowserWindowConstructorOptions) => Child;
};

export type WindowOpenResultLike<Child = Electron.WebContents> =
  | {
      action: "deny";
      createWindow?: never;
      overrideBrowserWindowOptions?: never;
      outlivesOpener?: never;
    }
  | (WindowOpenResponse<Child> & { action: "allow" });

export interface WebContentsLike {
  loadURL(url: string): Promise<void>;
  getURL(): string;
  getTitle(): string;
  reload(): void;
  reloadIgnoringCache(): void;
  stop(): void;
  setZoomFactor(factor: number): void;
  getZoomFactor(): number;
  setVisualZoomLevelLimits(min: number, max: number): Promise<void>;
  setZoomMode(mode: "isolated"): void;
  findInPage(
    text: string,
    options?: { forward?: boolean; findNext?: boolean; matchCase?: boolean },
  ): number;
  stopFindInPage(action: "clearSelection" | "keepSelection" | "activateSelection"): void;
  openDevTools(options?: { mode: "right" | "bottom" | "undocked" | "detach" }): void;
  closeDevTools(): void;
  isDevToolsOpened(): boolean;
  setDevToolsWebContents?(devToolsWebContents: WebContentsLike): void;
  isDestroyed?(): boolean;
  close(): void;
  focus?(): void;
  cut?(): void;
  copy?(): void;
  paste?(): void;
  undo?(): void;
  redo?(): void;
  selectAll?(): void;
  downloadURL?(url: string): void;
  inspectElement?(x: number, y: number): void;
  navigationHistory: WebNavigationHistoryLike;
  on(
    event:
      | "did-start-loading"
      | "did-stop-loading"
      | "did-finish-load"
      | "devtools-opened"
      | "devtools-closed",
    listener: () => void,
  ): void;
  on(
    event: "will-navigate",
    listener: (
      event: Electron.Event<Electron.WebContentsWillNavigateEventParams>,
      url: string,
    ) => void,
  ): void;
  on(
    event: "will-redirect",
    listener: (event: Electron.Event<Electron.WebContentsWillRedirectEventParams>) => void,
  ): void;
  on(
    event: "did-start-navigation" | "did-redirect-navigation",
    listener: (event: Electron.Event, url: string, inPlace: boolean, mainFrame: boolean) => void,
  ): void;
  on(
    event: "did-navigate" | "page-title-updated",
    listener: (event: Electron.Event, text: string) => void,
  ): void;
  on(
    event: "did-navigate-in-page",
    listener: (event: Electron.Event, url: string, mainFrame: boolean) => void,
  ): void;
  on(
    event: "did-fail-load",
    listener: (
      event: Electron.Event,
      code: number,
      description: string,
      url: string,
      mainFrame: boolean,
    ) => void,
  ): void;
  on(
    event: "found-in-page",
    listener: (event: Electron.Event, result: Electron.Result) => void,
  ): void;
  on(
    event: "context-menu",
    listener: (event: Electron.Event, params: Electron.ContextMenuParams) => void,
  ): void;
}

interface ManagedWebContents<Child> extends WebContentsLike {
  setWindowOpenHandler(
    handler: (details: WindowOpenDetailsLike) => WindowOpenResultLike<Child>,
  ): void;
}

export interface WebViewInstanceLike<Contents = WebContentsLike> {
  webContents: Contents;
  setBounds(bounds: ViewBounds): void;
  getBounds?(): ViewBounds;
  setVisible(visible: boolean): void;
}

export interface WebContextMenuParamsLike {
  x: number;
  y: number;
  linkURL: string;
  srcURL: string;
  mediaType: string;
  isEditable: boolean;
  selectionText: string;
  frameURL: string;
  pageURL: string;
  editFlags: {
    canUndo: boolean;
    canRedo: boolean;
    canCut: boolean;
    canCopy: boolean;
    canPaste: boolean;
    canDelete: boolean;
    canSelectAll: boolean;
  };
}

export interface WebContextMenuEvent {
  komaId: string;
  view: WebViewInstanceLike;
  webContents: WebContentsLike;
  params: WebContextMenuParamsLike;
}

export interface ChildWindowCreatedEvent {
  komaId: string;
  openerKomaId: string;
  url: string;
  foreground: boolean;
  disposition: string;
  view: WebViewInstanceLike;
}

export interface WebKomaManagerOptions<Contents = Electron.WebContents> {
  defaultZoomFactor?: number;
  createChildView?: (
    openerKomaId: string,
    url: string,
    foreground: boolean,
    createOptions: Electron.WebContentsViewConstructorOptions,
  ) => { komaId: string; view: WebViewInstanceLike<Contents> };
  onStateChange?: (state: WebKomaState) => void;
  onUrlCommitted?: (komaId: string, url: string) => void;
  onChildWindowCreated?: (event: ChildWindowCreatedEvent) => void;
  onExternalUrl?: (komaId: string, url: string) => void;
  onSnapshotInvalidated?: (
    komaId: string,
    reason: "navigation" | "spa-navigation" | "disposed",
  ) => void;
  onContextMenu?: (event: WebContextMenuEvent) => void;
}

interface ManagedWebEntry {
  view: WebViewInstanceLike;
  state: WebKomaState;
  lastSyncedUrl: string | null;
  isDevTools: boolean;
}

export function normalizeStartUrl(raw?: string | null): string {
  const trimmed = raw?.trim() ?? "";
  return trimmed.length === 0 ? "about:blank" : trimmed;
}

const BLOCKED_EXTERNAL_SCHEMES = new Set([
  "http:",
  "https:",
  "file:",
  "javascript:",
  "vbscript:",
  "data:",
  "blob:",
  "filesystem:",
  "about:",
  "chrome:",
  "chrome-extension:",
  "devtools:",
  "electron:",
  "view-source:",
  "ws:",
  "wss:",
]);

export function isExternalAppUrl(url: string): boolean {
  if (!url || /[\s\p{Cc}]/u.test(url) || !URL.canParse(url)) {
    return false;
  }
  const protocol = new URL(url).protocol.toLowerCase();
  return !BLOCKED_EXTERNAL_SCHEMES.has(protocol);
}

export function isSupportedNavigationScheme(rawUrl: string): boolean {
  const trimmed = rawUrl.trim();
  if (trimmed === "" || trimmed === "about:blank" || trimmed === "about:srcdoc") {
    return true;
  }
  if (isLocalHtmlUrl(trimmed)) {
    return true;
  }
  try {
    const parsed = new URL(trimmed);
    return SUPPORTED_SCHEMES.has(parsed.protocol.toLowerCase());
  } catch {
    return false;
  }
}

// Electron injects "<App>/<ver>" before Chrome/ and "Electron/<ver>" after it.
export function stripElectronUserAgent(userAgent: string): string {
  return userAgent
    .replace(/\s+Electron\/\S+/g, "")
    .replace(/(\(KHTML, like Gecko\))\s+\S+\s+(Chrome\/)/, "$1 $2")
    .trim();
}

export function formatAcceptLanguage(languages: readonly string[]): string {
  const entries: string[] = [];
  const seen = new Set<string>();
  const add = (tag: string) => {
    const trimmed = tag.trim();
    if (!trimmed) return;
    const key = trimmed.toLowerCase();
    if (seen.has(key)) return;
    seen.add(key);
    entries.push(trimmed);
  };

  for (const raw of languages) {
    add(raw);
    const base = raw.trim().split(/[-_]/, 1)[0];
    if (base && base.length >= 2) {
      add(base);
    }
  }

  return entries
    .slice(0, 10)
    .map((tag, index) => {
      if (index === 0) return tag;
      const q = Math.max(0.1, Math.round((1 - index * 0.1) * 10) / 10);
      return `${tag};q=${q.toFixed(1)}`;
    })
    .join(", ");
}

function clampZoomFactor(factor: number): number {
  if (!Number.isFinite(factor)) {
    throw new Error(`Invalid zoom factor: ${String(factor)}`);
  }
  return Math.min(MAX_ZOOM_FACTOR, Math.max(MIN_ZOOM_FACTOR, Math.round(factor * 100) / 100));
}

export function classifyLoadError(errorCode: number, errorDescription: string): WebErrorKind {
  if (errorCode === -102) {
    return "connection-refused";
  }
  if (
    errorCode === -107 ||
    errorCode === -113 ||
    (errorCode <= -200 && errorCode >= -299) ||
    /ssl|tls|cert/i.test(errorDescription)
  ) {
    return "tls-handshake";
  }
  return "other";
}

function isErrorPageUrl(url: string): boolean {
  return url.startsWith("chrome-error://");
}

export class WebKomaManager<Contents extends ManagedWebContents<Contents> = Electron.WebContents> {
  private readonly entries = new Map<string, ManagedWebEntry>();
  private defaultZoomFactor: number;
  private readonly createChildView: WebKomaManagerOptions<Contents>["createChildView"];
  private readonly onStateChange: ((state: WebKomaState) => void) | undefined;
  private readonly onUrlCommitted: WebKomaManagerOptions<Contents>["onUrlCommitted"];
  private readonly onChildWindowCreated: ((event: ChildWindowCreatedEvent) => void) | undefined;
  private readonly onExternalUrl: ((komaId: string, url: string) => void) | undefined;
  private readonly onSnapshotInvalidated:
    | ((komaId: string, reason: "navigation" | "spa-navigation" | "disposed") => void)
    | undefined;
  private readonly onContextMenu: ((event: WebContextMenuEvent) => void) | undefined;

  constructor(options: WebKomaManagerOptions<Contents> = {}) {
    this.defaultZoomFactor = clampZoomFactor(options.defaultZoomFactor ?? DEFAULT_ZOOM_FACTOR);
    this.createChildView = options.createChildView;
    this.onStateChange = options.onStateChange;
    this.onUrlCommitted = options.onUrlCommitted;
    this.onChildWindowCreated = options.onChildWindowCreated;
    this.onExternalUrl = options.onExternalUrl;
    this.onSnapshotInvalidated = options.onSnapshotInvalidated;
    this.onContextMenu = options.onContextMenu;
  }

  registerView(
    komaId: string,
    view: WebViewInstanceLike<Contents>,
    options?: { initialUrl?: string | null; zoomFactor?: number; openerKomaId?: string },
  ): WebKomaState {
    validateIpcRequest("validate-koma-id", [komaId]);
    if (this.entries.has(komaId)) {
      throw new Error(`WebKoma already registered for KomaId: ${komaId}`);
    }

    const initialUrl = normalizeStartUrl(options?.initialUrl);
    const zoomFactor = clampZoomFactor(options?.zoomFactor ?? this.defaultZoomFactor);
    const state: WebKomaState = {
      komaId,
      url: initialUrl,
      title: "",
      loading: false,
      canGoBack: false,
      canGoForward: false,
      zoomFactor,
      lastError: null,
      findState: null,
      devToolsOpen: false,
      ...(options?.openerKomaId ? { openerKomaId: options.openerKomaId } : {}),
    };

    const entry: ManagedWebEntry = {
      view,
      state,
      lastSyncedUrl: initialUrl === "about:blank" ? null : initialUrl,
      isDevTools: false,
    };
    view.webContents.setZoomMode("isolated");
    this.entries.set(komaId, entry);
    this.bindWebContentsEvents(entry, view.webContents);

    if (isSupportedNavigationScheme(initialUrl)) {
      this.applyZoom(entry);
    }

    return this.cloneState(state);
  }

  markDevToolsView(komaId: string): void {
    const entry = this.entries.get(komaId);
    if (entry) {
      entry.isDevTools = true;
    }
  }

  unregisterView(komaId: string): boolean {
    const deleted = this.entries.delete(komaId);
    if (deleted) {
      this.onSnapshotInvalidated?.(komaId, "disposed");
    }
    return deleted;
  }

  getState(komaId: string): WebKomaState | undefined {
    const entry = this.entries.get(komaId);
    return entry ? this.cloneState(entry.state) : undefined;
  }

  listStates(): WebKomaState[] {
    return [...this.entries.values()].map((entry) => this.cloneState(entry.state));
  }

  async navigate(komaId: string, rawUrl: string): Promise<boolean> {
    const entry = this.requireEntry(komaId);
    const url = normalizeStartUrl(rawUrl);
    if (!isSupportedNavigationScheme(url)) {
      this.onExternalUrl?.(komaId, url);
      return false;
    }
    entry.state.lastError = null;
    this.emitStateChange(entry);
    await entry.view.webContents.loadURL(url);
    return true;
  }

  clearError(komaId: string): void {
    const entry = this.entries.get(komaId);
    if (!entry || !entry.state.lastError) return;
    entry.state.lastError = null;
    this.emitStateChange(entry);
  }

  goBack(komaId: string): boolean {
    const entry = this.requireEntry(komaId);
    if (!entry.view.webContents.navigationHistory.canGoBack()) {
      return false;
    }
    entry.view.webContents.navigationHistory.goBack();
    return true;
  }

  goForward(komaId: string): boolean {
    const entry = this.requireEntry(komaId);
    if (!entry.view.webContents.navigationHistory.canGoForward()) {
      return false;
    }
    entry.view.webContents.navigationHistory.goForward();
    return true;
  }

  reload(komaId: string, options?: { ignoreCache?: boolean }): boolean {
    const entry = this.requireEntry(komaId);
    const failed = entry.state.lastError;
    if (failed && failed.validatedURL && isSupportedNavigationScheme(failed.validatedURL)) {
      const targetUrl = failed.validatedURL;
      entry.state.lastError = null;
      this.emitStateChange(entry);
      void entry.view.webContents.loadURL(targetUrl).catch(() => {
        // did-fail-load handles failure state updates.
      });
      return true;
    }
    if (options?.ignoreCache) {
      entry.view.webContents.reloadIgnoringCache();
    } else {
      entry.view.webContents.reload();
    }
    return true;
  }

  stop(komaId: string): void {
    const entry = this.requireEntry(komaId);
    entry.view.webContents.stop();
  }

  setZoomFactor(komaId: string, factor: number): number {
    const entry = this.requireEntry(komaId);
    const clamped = clampZoomFactor(factor);
    entry.state.zoomFactor = clamped;
    this.applyZoom(entry);
    this.emitStateChange(entry);
    return clamped;
  }

  zoomIn(komaId: string): number {
    const entry = this.requireEntry(komaId);
    return this.setZoomFactor(komaId, entry.state.zoomFactor + ZOOM_STEP);
  }

  zoomOut(komaId: string): number {
    const entry = this.requireEntry(komaId);
    return this.setZoomFactor(komaId, entry.state.zoomFactor - ZOOM_STEP);
  }

  setDefaultZoomFactor(zoomFactor: number): void {
    this.defaultZoomFactor = clampZoomFactor(zoomFactor);
  }

  getDefaultZoomFactor(): number {
    return this.defaultZoomFactor;
  }

  resetZoom(komaId: string): number {
    const wc = this.requireEntry(komaId).view.webContents;
    void wc
      .setVisualZoomLevelLimits(1, 1)
      .then(() => wc.setVisualZoomLevelLimits(1, MAX_ZOOM_FACTOR))
      .catch(() => {});
    return this.setZoomFactor(komaId, this.defaultZoomFactor);
  }

  findInPage(
    komaId: string,
    text: string,
    options?: { forward?: boolean; findNext?: boolean; matchCase?: boolean },
  ): number | null {
    const entry = this.requireEntry(komaId);
    if (text.length === 0) {
      this.stopFindInPage(komaId, "clearSelection");
      return null;
    }
    entry.state.findState = {
      text,
      activeMatchOrdinal:
        entry.state.findState?.text === text ? entry.state.findState.activeMatchOrdinal : 0,
      matches: entry.state.findState?.text === text ? entry.state.findState.matches : 0,
      finalUpdate: false,
    };
    const requestId = entry.view.webContents.findInPage(text, {
      forward: options?.forward ?? true,
      findNext: options?.findNext ?? false,
      matchCase: options?.matchCase ?? false,
    });
    this.emitStateChange(entry);
    return requestId;
  }

  stopFindInPage(
    komaId: string,
    action: "clearSelection" | "keepSelection" | "activateSelection" = "clearSelection",
  ): void {
    const entry = this.requireEntry(komaId);
    entry.view.webContents.stopFindInPage(action);
    entry.state.findState = null;
    this.emitStateChange(entry);
  }

  openDevTools(komaId: string, mode: "right" | "bottom" | "undocked" | "detach" = "detach"): void {
    const entry = this.requireEntry(komaId);
    entry.view.webContents.openDevTools({ mode });
    entry.state.devToolsOpen = entry.view.webContents.isDevToolsOpened();
    this.emitStateChange(entry);
  }

  closeDevTools(komaId: string): void {
    const entry = this.requireEntry(komaId);
    entry.view.webContents.closeDevTools();
    entry.state.devToolsOpen = entry.view.webContents.isDevToolsOpened();
    this.emitStateChange(entry);
  }

  toggleDevTools(
    komaId: string,
    mode: "right" | "bottom" | "undocked" | "detach" = "detach",
  ): boolean {
    const entry = this.requireEntry(komaId);
    if (entry.view.webContents.isDevToolsOpened()) {
      this.closeDevTools(komaId);
      return false;
    }
    this.openDevTools(komaId, mode);
    return true;
  }

  private bindWebContentsEvents(entry: ManagedWebEntry, wc: Contents): void {
    wc.on("will-navigate", (event: { preventDefault: () => void }, url: string) => {
      if (entry.isDevTools && url.startsWith("devtools:")) {
        return;
      }
      if (!isSupportedNavigationScheme(url)) {
        event.preventDefault();
        this.onExternalUrl?.(entry.state.komaId, url);
      }
    });

    wc.on("will-redirect", (event: Electron.Event<Electron.WebContentsWillRedirectEventParams>) => {
      if (event.isMainFrame && isExternalAppUrl(event.url)) {
        event.preventDefault();
        this.onExternalUrl?.(entry.state.komaId, event.url);
      }
    });

    wc.setWindowOpenHandler((details: WindowOpenDetailsLike): WindowOpenResultLike<Contents> => {
      if (!isSupportedNavigationScheme(details.url)) {
        this.onExternalUrl?.(entry.state.komaId, details.url);
        return { action: "deny" };
      }
      const createChildView = this.createChildView;
      if (!createChildView) {
        return { action: "deny" };
      }
      const foreground = details.disposition !== "background-tab";
      const initialUrl = normalizeStartUrl(details.url);
      const openerKomaId = entry.state.komaId;

      return {
        action: "allow",
        outlivesOpener: true,
        // Workspace placement, not navigation in the new view, owns focus.
        overrideBrowserWindowOptions: { webPreferences: { focusOnNavigation: false } },
        createWindow: (options) => {
          const { komaId: childKomaId, view: childView } = createChildView(
            openerKomaId,
            initialUrl,
            foreground,
            options,
          );
          this.registerView(childKomaId, childView, {
            initialUrl,
            zoomFactor: this.defaultZoomFactor,
            openerKomaId,
          });
          this.onChildWindowCreated?.({
            komaId: childKomaId,
            openerKomaId,
            url: initialUrl,
            foreground,
            disposition: details.disposition,
            view: childView,
          });
          return childView.webContents;
        },
      };
    });

    wc.on("did-start-loading", () => {
      entry.state.loading = true;
      this.emitStateChange(entry);
    });

    wc.on("did-stop-loading", () => {
      entry.state.loading = false;
      this.syncHistoryFlags(entry);
      this.emitStateChange(entry);
    });

    wc.on(
      "did-start-navigation",
      (_event: unknown, url: string, _isInPlace: boolean, isMainFrame: boolean) => {
        if (!isMainFrame) {
          return;
        }
        // Do not overwrite committed URL before navigation commits; aborted/download navigations must leave the live URL intact.
        if (url && !isErrorPageUrl(url) && entry.state.lastError !== null) {
          entry.state.lastError = null;
          this.emitStateChange(entry);
        }
      },
    );

    wc.on(
      "did-redirect-navigation",
      (_event: unknown, _url: string, _isInPlace: boolean, _isMainFrame: boolean) => {
        // Redirects are not yet committed; wait for did-navigate to update state.url.
      },
    );

    wc.on("did-navigate", (_event: unknown, url: string) => {
      const normalized = url && !isErrorPageUrl(url) ? normalizeStartUrl(url) : entry.state.url;
      entry.state.title = "";
      entry.state.url = normalized;
      entry.state.lastError = null;
      this.syncHistoryFlags(entry);
      this.applyZoom(entry);
      this.commitUrl(entry);
      this.onSnapshotInvalidated?.(entry.state.komaId, "navigation");
      this.emitStateChange(entry);
    });

    wc.on("did-navigate-in-page", (_event: unknown, url: string, isMainFrame: boolean) => {
      if (!isMainFrame) {
        return;
      }
      if (url && !isErrorPageUrl(url)) {
        entry.state.url = normalizeStartUrl(url);
      }
      this.syncHistoryFlags(entry);
      this.applyZoom(entry);
      this.commitUrl(entry);
      this.onSnapshotInvalidated?.(entry.state.komaId, "spa-navigation");
      this.emitStateChange(entry);
    });

    wc.on("did-finish-load", () => {
      void wc.setVisualZoomLevelLimits(1, MAX_ZOOM_FACTOR).catch(() => {});
      this.applyZoom(entry);
      const liveTitle = wc.getTitle();
      if (liveTitle) {
        entry.state.title = liveTitle;
      }
      this.syncHistoryFlags(entry);
      this.emitStateChange(entry);
    });

    wc.on(
      "did-fail-load",
      (
        _event: unknown,
        errorCode: number,
        errorDescription: string,
        validatedURL: string,
        isMainFrame: boolean,
      ) => {
        if (!isMainFrame || errorCode === -3) {
          return;
        }
        const failedUrl =
          validatedURL && !isErrorPageUrl(validatedURL) ? validatedURL : entry.state.url;
        entry.state.lastError = {
          errorCode,
          errorDescription,
          validatedURL: failedUrl,
          kind: classifyLoadError(errorCode, errorDescription),
        };
        entry.state.url = normalizeStartUrl(failedUrl);
        entry.state.loading = false;
        this.syncHistoryFlags(entry);
        this.emitStateChange(entry);
      },
    );

    wc.on("page-title-updated", (_event: unknown, title: string) => {
      entry.state.title = title;
      this.emitStateChange(entry);
    });

    wc.on(
      "found-in-page",
      (
        _event: unknown,
        result: { activeMatchOrdinal: number; matches: number; finalUpdate: boolean },
      ) => {
        if (!entry.state.findState) {
          return;
        }
        entry.state.findState = {
          ...entry.state.findState,
          activeMatchOrdinal: result.activeMatchOrdinal,
          matches: result.matches,
          finalUpdate: result.finalUpdate,
        };
        this.emitStateChange(entry);
      },
    );

    wc.on("devtools-opened", () => {
      entry.state.devToolsOpen = true;
      this.emitStateChange(entry);
    });

    wc.on("devtools-closed", () => {
      entry.state.devToolsOpen = false;
      this.emitStateChange(entry);
    });

    wc.on("context-menu", (_event: unknown, params: WebContextMenuParamsLike) => {
      this.onContextMenu?.({
        komaId: entry.state.komaId,
        view: entry.view,
        webContents: wc,
        params,
      });
    });
  }

  private applyZoom(entry: ManagedWebEntry): void {
    entry.view.webContents.setZoomFactor(entry.state.zoomFactor);
  }

  private syncHistoryFlags(entry: ManagedWebEntry): void {
    entry.state.canGoBack = entry.view.webContents.navigationHistory.canGoBack();
    entry.state.canGoForward = entry.view.webContents.navigationHistory.canGoForward();
  }

  private commitUrl(entry: ManagedWebEntry): void {
    const url = entry.state.url;
    if (
      entry.isDevTools ||
      url.length === 0 ||
      isErrorPageUrl(url) ||
      url.startsWith("devtools:")
    ) {
      return;
    }
    if (entry.lastSyncedUrl === null && url === "about:blank") {
      return;
    }
    if (entry.lastSyncedUrl === url) {
      return;
    }
    entry.lastSyncedUrl = url;
    this.onUrlCommitted?.(entry.state.komaId, url);
  }

  private emitStateChange(entry: ManagedWebEntry): void {
    this.onStateChange?.(this.cloneState(entry.state));
  }

  private requireEntry(komaId: string): ManagedWebEntry {
    const entry = this.entries.get(komaId);
    if (!entry) {
      throw new Error(`Unknown WebKoma: ${komaId}`);
    }
    return entry;
  }

  private cloneState(state: WebKomaState): WebKomaState {
    return {
      ...state,
      lastError: state.lastError ? { ...state.lastError } : null,
      findState: state.findState ? { ...state.findState } : null,
    };
  }
}

export interface DevToolsKomaHost {
  getWebContents(komaId: string): WebContentsLike | undefined;
  getTargetLabel(komaId: string): string;
  createDevToolsKoma(targetKomaId: string, label: string): string;
  ensureView(komaId: string): void;
  markDevToolsView(komaId: string): void;
  focusKoma(komaId: string): void;
  closeKoma(komaId: string): void;
}

/** Pairs target Web Komas with dedicated DevTools Web Komas via `setDevToolsWebContents`. */
export class DevToolsKomaController {
  private readonly devToolsByTarget = new Map<string, string>();
  private readonly targetByDevTools = new Map<string, string>();

  constructor(private readonly host: DevToolsKomaHost) {}

  getDevToolsKomaId(targetKomaId: string): string | undefined {
    return this.devToolsByTarget.get(targetKomaId);
  }

  isDevToolsKoma(komaId: string): boolean {
    return this.targetByDevTools.has(komaId);
  }

  open(targetKomaId: string, inspectPoint?: { x: number; y: number }): string | null {
    const targetWc = this.host.getWebContents(targetKomaId);
    if (!targetWc || targetWc.isDestroyed?.()) {
      return null;
    }
    if (this.targetByDevTools.has(targetKomaId)) {
      targetWc.openDevTools({ mode: "detach" });
      if (inspectPoint) {
        targetWc.inspectElement?.(Math.round(inspectPoint.x), Math.round(inspectPoint.y));
      }
      return null;
    }

    const existingId = this.devToolsByTarget.get(targetKomaId);
    if (existingId && this.host.getWebContents(existingId)) {
      this.host.focusKoma(existingId);
      if (inspectPoint) {
        targetWc.inspectElement?.(Math.round(inspectPoint.x), Math.round(inspectPoint.y));
      }
      return existingId;
    }

    if (!targetWc.setDevToolsWebContents) {
      targetWc.openDevTools({ mode: "detach" });
      if (inspectPoint) {
        targetWc.inspectElement?.(Math.round(inspectPoint.x), Math.round(inspectPoint.y));
      }
      return null;
    }

    const targetLabel = this.host.getTargetLabel(targetKomaId).trim();
    const label = targetLabel ? `DevTools: ${targetLabel}` : "DevTools";
    const devToolsKomaId = this.host.createDevToolsKoma(targetKomaId, label);
    this.host.ensureView(devToolsKomaId);
    const devToolsWc = this.host.getWebContents(devToolsKomaId);
    if (!devToolsWc || devToolsWc.isDestroyed?.()) {
      this.host.closeKoma(devToolsKomaId);
      return null;
    }

    this.host.markDevToolsView(devToolsKomaId);
    this.devToolsByTarget.set(targetKomaId, devToolsKomaId);
    this.targetByDevTools.set(devToolsKomaId, targetKomaId);

    targetWc.setDevToolsWebContents(devToolsWc);
    targetWc.openDevTools({ mode: "detach" });
    if (inspectPoint) {
      targetWc.inspectElement?.(Math.round(inspectPoint.x), Math.round(inspectPoint.y));
    }
    return devToolsKomaId;
  }

  toggle(targetKomaId: string): boolean {
    const existingId = this.devToolsByTarget.get(targetKomaId);
    if (existingId && this.host.getWebContents(existingId)) {
      this.closeForTarget(targetKomaId);
      return false;
    }
    return this.open(targetKomaId) !== null;
  }

  closeForTarget(targetKomaId: string): void {
    const devToolsKomaId = this.devToolsByTarget.get(targetKomaId);
    if (!devToolsKomaId) {
      return;
    }
    this.devToolsByTarget.delete(targetKomaId);
    this.targetByDevTools.delete(devToolsKomaId);
    const targetWc = this.host.getWebContents(targetKomaId);
    if (targetWc && !targetWc.isDestroyed?.() && targetWc.isDevToolsOpened()) {
      targetWc.closeDevTools();
    }
    if (this.host.getWebContents(devToolsKomaId)) {
      this.host.closeKoma(devToolsKomaId);
    }
  }

  handleDevToolsClosed(targetKomaId: string): void {
    const devToolsKomaId = this.devToolsByTarget.get(targetKomaId);
    if (!devToolsKomaId) {
      return;
    }
    this.devToolsByTarget.delete(targetKomaId);
    this.targetByDevTools.delete(devToolsKomaId);
    if (this.host.getWebContents(devToolsKomaId)) {
      this.host.closeKoma(devToolsKomaId);
    }
  }

  handleViewClosed(komaId: string): void {
    const targetKomaId = this.targetByDevTools.get(komaId);
    if (targetKomaId) {
      this.targetByDevTools.delete(komaId);
      this.devToolsByTarget.delete(targetKomaId);
      const targetWc = this.host.getWebContents(targetKomaId);
      if (targetWc && !targetWc.isDestroyed?.() && targetWc.isDevToolsOpened()) {
        targetWc.closeDevTools();
      }
      return;
    }
    this.closeForTarget(komaId);
  }
}
