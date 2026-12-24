import { isObjectRecord } from "../../shared/record.js";
import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolveDesktopAssetPath, webDocStartPreloadPath } from "../../platform/paths.js";

export type VimiumOverride = "inherit" | "enabled" | "disabled";

export interface WebNavigationConfig {
  enabled: boolean;
  ignoredHosts: string[];
  hintCharacters: string;
}

export interface WebNavEvent {
  komaId: string;
  action: string;
  url?: string | undefined;
  title?: string | undefined;
  focused?: boolean | undefined;
}

export type KomaApiEvent =
  | {
      kind: "focus-koma";
      callerKomaId: string;
      targetKomaId: string;
    }
  | {
      kind: "show-toast";
      callerKomaId: string;
      message: string;
      severity: string;
    };

export interface WebNotification {
  profileKey: string;
  komaId: string;
  title: string;
  body: string;
}

export interface WebBridgeManagerOptions {
  profileKey?: string | undefined;
  vimium?:
    | {
        enabled?: boolean | undefined;
        ignoredHosts?: string[] | undefined;
        hintCharacters?: string | undefined;
      }
    | undefined;
  onWebNav?: ((event: WebNavEvent) => void) | undefined;
  onKomaApi?: ((event: KomaApiEvent) => void) | undefined;
  onNotification?: ((notification: WebNotification) => void) | undefined;
  onAltScroll?: ((delta: number) => void) | undefined;
}

const DEFAULT_HINT_CHARACTERS = "sadfjklewcmpgh";
const WEB_NAV_MARK = "__KOMA_WEB_NAV__:";
const KOMA_API_MARK = "__KOMA_API__:";
const NOTIFICATION_MARK = "__KOMA_WEB_NOTIFICATION__:";
const MAX_NOTIFICATION_PAYLOAD_BYTES = 4_096;

function resolveAssetPath(filename: string): string {
  return resolveDesktopAssetPath(filename);
}

let cachedScripts: {
  webNavigation: string;
  webNotifications: string;
  komaApi: string;
} | null = null;

function loadScripts(): { webNavigation: string; webNotifications: string; komaApi: string } {
  if (!cachedScripts) {
    cachedScripts = {
      webNavigation: readFileSync(resolveAssetPath("WebNavigation.js"), "utf8"),
      webNotifications: readFileSync(resolveAssetPath("WebNotifications.js"), "utf8"),
      komaApi: readFileSync(resolveAssetPath("KomaAPI.js"), "utf8"),
    };
  }
  return cachedScripts;
}

export function isLocalHtmlUrl(url: string): boolean {
  const lower = url.toLowerCase();
  const pathPart = lower.split(/[?#]/, 1)[0] ?? "";
  return lower.startsWith("file://") && (pathPart.endsWith(".html") || pathPart.endsWith(".htm"));
}

function validateKomaApiUrl(enabled: boolean, url: string): void {
  if (enabled && !isLocalHtmlUrl(url)) {
    throw new Error("--koma-api requires a local .html or .htm file");
  }
}

function hostMatchesIgnoredPattern(host: string, pattern: string): boolean {
  const h = host.trim().replace(/\.+$/, "").toLowerCase();
  const raw = pattern.trim().replace(/\.+$/, "").toLowerCase();
  const p = raw.startsWith("*.") ? raw.slice(2) : raw;
  if (!h || !p) {
    return false;
  }
  return h === p || h.endsWith(`.${p}`);
}

export function isEffectiveVimiumEnabled(
  url: string,
  config: WebNavigationConfig,
  override: VimiumOverride,
): boolean {
  if (override === "disabled") {
    return false;
  }
  if (override === "enabled") {
    return true;
  }
  if (!config.enabled) {
    return false;
  }
  try {
    const host = new URL(url).hostname;
    if (host && config.ignoredHosts.some((p) => hostMatchesIgnoredPattern(host, p))) {
      return false;
    }
  } catch {
    // Non-URL / about:blank falls back to config.enabled.
  }
  return true;
}

function cleanNotificationText(value: string, limit: number): string {
  let out = "";
  for (const ch of value) {
    const code = ch.codePointAt(0) ?? 0;
    if (
      code < 0x20 ||
      code === 0x7f ||
      (code >= 0x2028 && code <= 0x202e) ||
      (code >= 0x2066 && code <= 0x2069)
    ) {
      continue;
    }
    out += ch;
    if (out.length >= limit) {
      break;
    }
  }
  return out;
}

export function parseNotificationConsoleLine(
  profileKey: string,
  komaId: string,
  token: string,
  currentUrl: string,
  isMainFrame: boolean,
  line: string,
): WebNotification | null {
  if (!isMainFrame || !token) {
    return null;
  }
  const prefix = `${NOTIFICATION_MARK}${token}:`;
  if (!line.startsWith(prefix)) {
    return null;
  }
  const payload = line.slice(prefix.length);
  if (Buffer.byteLength(payload, "utf8") > MAX_NOTIFICATION_PAYLOAD_BYTES) {
    return null;
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(payload);
  } catch {
    return null;
  }
  if (
    !isObjectRecord(parsed) ||
    typeof parsed.origin !== "string" ||
    typeof parsed.title !== "string"
  ) {
    return null;
  }
  let urlObj: URL;
  try {
    urlObj = new URL(currentUrl);
  } catch {
    return null;
  }
  if (urlObj.protocol !== "http:" && urlObj.protocol !== "https:") {
    return null;
  }
  if (parsed.origin !== urlObj.origin) {
    return null;
  }
  const title = cleanNotificationText(parsed.title, 120);
  const body = cleanNotificationText(typeof parsed.body === "string" ? parsed.body : "", 360);
  return {
    profileKey,
    komaId,
    title: title ? `${urlObj.host} — ${title}` : urlObj.host,
    body,
  };
}

function buildWebNavigationConfigureExpr(
  config: WebNavigationConfig,
  override: VimiumOverride,
): string {
  const paused = override === "disabled";
  const forceEnabled = override === "enabled";
  const payload = JSON.stringify({
    enabled: config.enabled,
    alphabet: config.hintCharacters || DEFAULT_HINT_CHARACTERS,
    reduceMotion: false,
    ignoredHosts: config.ignoredHosts,
    paused,
    forceEnabled,
  });
  return `(() => {\nwindow.__komaWebNavigation?.configure(${payload});\nreturn true;\n})()`;
}

function buildWebNavigationInjectExpr(
  token: string,
  config: WebNavigationConfig,
  override: VimiumOverride,
): string {
  const scripts = loadScripts();
  const prefix = JSON.stringify(`${WEB_NAV_MARK}${token}:`);
  const configure = buildWebNavigationConfigureExpr(config, override);
  return (
    `(() => {\n` +
    `if (window.top !== window) return false;\n` +
    `const emit = console.debug.bind(console);\n` +
    `const stringify = JSON.stringify;\n` +
    `const prefix = ${prefix};\n` +
    `globalThis.__komaWebNavTransport = { postMessage(msg) { emit(prefix + stringify(msg)); } };\n` +
    `${scripts.webNavigation}\n` +
    `${configure}\n` +
    `return true;\n` +
    `})()`
  );
}

function formatMarkdownLink(title: string | undefined, url: string): string {
  const normalized = (title ?? "").split(/\s+/).filter(Boolean).join(" ");
  const label = normalized ? normalized.replaceAll("[", "\\[").replaceAll("]", "\\]") : url;
  return `[${label}](${url})`;
}

export type WebNavUiActionKind =
  | "open-palette"
  | "edit-url"
  | "open-url"
  | "open-current-page-in-new-koma"
  | "focus-first-koma"
  | "focus-last-koma"
  | "copy-sheet-id"
  | "keep-in-drawer";

export interface WebNavRouteDeps {
  resolveWebUrl(input: string): string;
  createWebKoma(openerKomaId: string, url: string, foreground: boolean): void;
  navigateWebKoma(komaId: string, url: string): void;
  closeKoma(komaId: string): void;
  reopenClosedKoma(): void;
  duplicateFocusedKoma(): void;
  focusRelativeKoma(delta: number): void;
  toggleOverview(): void;
  copyText(text: string): void;
  readClipboardText(): string | Promise<string>;
  toast(message: string): void;
  onUiAction?: ((action: WebNavUiActionKind, event: WebNavEvent) => void) | undefined;
}

export function routeWebNavEvent(ev: WebNavEvent, deps: WebNavRouteDeps): boolean {
  switch (ev.action) {
    case "openKoma":
    case "commandOpenKoma":
      if (!ev.url) return false;
      deps.createWebKoma(ev.komaId, ev.url, ev.focused === true);
      return true;
    case "keepInDrawer":
      if (!ev.url) return false;
      deps.onUiAction?.("keep-in-drawer", ev);
      return true;
    case "removeKoma":
      deps.closeKoma(ev.komaId);
      return true;
    case "restoreKoma":
      deps.reopenClosedKoma();
      return true;
    case "duplicateKoma":
      deps.duplicateFocusedKoma();
      return true;
    case "focusFirstKoma":
      deps.onUiAction?.("focus-first-koma", ev);
      return true;
    case "focusLastKoma":
      deps.onUiAction?.("focus-last-koma", ev);
      return true;
    case "focusNextKoma":
      deps.focusRelativeKoma(1);
      return true;
    case "focusPreviousKoma":
      deps.focusRelativeKoma(-1);
      return true;
    case "showOverview":
      deps.toggleOverview();
      return true;
    case "openPalette":
      deps.onUiAction?.("open-palette", ev);
      return true;
    case "openURL":
      deps.onUiAction?.("open-url", ev);
      return true;
    case "editCurrentPage":
      deps.onUiAction?.("edit-url", ev);
      return true;
    case "openCurrentPageInNewKoma":
      deps.onUiAction?.("open-current-page-in-new-koma", ev);
      return true;
    case "pasteURL":
    case "pasteURLInNewKoma": {
      const applyPastedUrl = (text: string) => {
        const raw = text.trim();
        if (!raw) {
          deps.toast("Clipboard is empty");
          return false;
        }
        const url = deps.resolveWebUrl(raw);
        if (ev.action === "pasteURL") {
          deps.navigateWebKoma(ev.komaId, url);
        } else {
          deps.createWebKoma(ev.komaId, url, true);
        }
        return true;
      };
      const value = deps.readClipboardText();
      if (typeof value === "string") {
        return applyPastedUrl(value);
      }
      void value
        .then((text) => applyPastedUrl(text))
        .catch((err: unknown) => {
          deps.toast(err instanceof Error ? err.message : String(err));
        });
      return true;
    }
    case "copyURL":
      if (!ev.url) return false;
      deps.copyText(ev.url);
      deps.toast("URL copied");
      return true;
    case "copyMarkdownLink":
      if (!ev.url) return false;
      deps.copyText(formatMarkdownLink(ev.title, ev.url));
      deps.toast("Markdown link copied");
      return true;
    case "copyKomaID":
      deps.copyText(ev.komaId);
      deps.toast("Koma ID copied");
      return true;
    case "copySheetID":
      deps.onUiAction?.("copy-sheet-id", ev);
      return true;
    default:
      return false;
  }
}

const NOTIF_GUARD_KEY = "__komaNotificationsInstalled";

function buildNotificationInjectExpr(token: string): string {
  const scripts = loadScripts();
  const prefix = JSON.stringify(`${NOTIFICATION_MARK}${token}:`);
  return (
    `(() => {\n` +
    `if (globalThis.${NOTIF_GUARD_KEY}) return false;\n` +
    `${scripts.webNotifications}(${prefix});\n` +
    `Object.defineProperty(globalThis, ${JSON.stringify(NOTIF_GUARD_KEY)}, { value: true });\n` +
    `return true;\n` +
    `})()`
  );
}

function buildKomaApiInjectExpr(token: string): string {
  const scripts = loadScripts();
  const prefix = JSON.stringify(`${KOMA_API_MARK}${token}:`);
  return (
    `(() => {\n` +
    `if (window.top !== window) return false;\n` +
    `const emit = console.debug.bind(console);\n` +
    `const stringify = JSON.stringify;\n` +
    `const prefix = ${prefix};\n` +
    `const komaAPITransport = { postMessage(msg) { emit(prefix + stringify(msg)); return Promise.resolve(); } };\n` +
    `${scripts.komaApi}\n` +
    `return true;\n` +
    `})()`
  );
}

interface BridgeContents {
  on(event: "did-navigate", listener: (event: Electron.Event, url: string) => void): void;
  on(event: "did-finish-load", listener: () => void): void;
  on(
    event: "console-message",
    listener: (details: Electron.Event<Electron.WebContentsConsoleMessageEventParams>) => void,
  ): void;
  mainFrame?: unknown;
  getURL?(): string;
  executeJavaScript?(code: string): Promise<unknown>;
}

interface ViewBridgeState {
  komaId: string;
  wc: BridgeContents;
  token: string;
  currentUrl: string;
  vimiumOverride: VimiumOverride;
  komaApiEnabled: boolean;
  komaApiPermittedUrl: string | null;
}

const WEB_DOC_START_CHANNEL = "koma:web-doc-start";
export const WEB_ALT_SCROLL_CHANNEL = "koma:web-alt-scroll";
const MAX_ALT_SCROLL_DELTA = 2000;
const wcToBridgeManager = new WeakMap<object, WebBridgeManager>();
const registeredIpcMains = new WeakSet<object>();
const registeredSessions = new WeakSet<object>();

export class WebBridgeManager {
  private readonly profileKey: string;
  private vimiumConfig: WebNavigationConfig;
  private readonly views = new Map<string, ViewBridgeState>();
  private readonly notifications: WebNotification[] = [];
  private readonly onWebNav: ((event: WebNavEvent) => void) | undefined;
  private readonly onKomaApi: ((event: KomaApiEvent) => void) | undefined;
  private readonly onNotification: ((notification: WebNotification) => void) | undefined;
  private readonly onAltScroll: ((delta: number) => void) | undefined;

  constructor(options: WebBridgeManagerOptions = {}) {
    this.profileKey = options.profileKey ?? "default";
    this.vimiumConfig = {
      enabled: options.vimium?.enabled ?? true,
      ignoredHosts: [...(options.vimium?.ignoredHosts ?? [])],
      hintCharacters: options.vimium?.hintCharacters || DEFAULT_HINT_CHARACTERS,
    };
    this.onWebNav = options.onWebNav;
    this.onKomaApi = options.onKomaApi;
    this.onNotification = options.onNotification;
    this.onAltScroll = options.onAltScroll;
  }

  getProfileKey(): string {
    return this.profileKey;
  }

  getVimiumConfig(): WebNavigationConfig {
    return {
      enabled: this.vimiumConfig.enabled,
      ignoredHosts: [...this.vimiumConfig.ignoredHosts],
      hintCharacters: this.vimiumConfig.hintCharacters,
    };
  }

  updateVimiumConfig(config: Partial<WebNavigationConfig>): void {
    this.vimiumConfig = {
      enabled: config.enabled ?? this.vimiumConfig.enabled,
      ignoredHosts: config.ignoredHosts ? [...config.ignoredHosts] : this.vimiumConfig.ignoredHosts,
      hintCharacters: config.hintCharacters || this.vimiumConfig.hintCharacters,
    };
    for (const view of this.views.values()) {
      const expr = buildWebNavigationConfigureExpr(this.vimiumConfig, view.vimiumOverride);
      void view.wc.executeJavaScript?.(expr)?.catch(() => {});
    }
  }

  isVimiumEnabled(komaId: string, url: string): boolean {
    return isEffectiveVimiumEnabled(url, this.vimiumConfig, this.getVimiumOverride(komaId));
  }

  getVimiumOverride(komaId: string): VimiumOverride {
    return this.views.get(komaId)?.vimiumOverride ?? "inherit";
  }

  setVimiumOverride(komaId: string, override: VimiumOverride): void {
    const view = this.views.get(komaId);
    if (!view) {
      return;
    }
    view.vimiumOverride = override;
    const expr = buildWebNavigationConfigureExpr(this.vimiumConfig, override);
    void view.wc.executeJavaScript?.(expr)?.catch(() => {});
  }

  enableKomaApi(komaId: string, url: string): void {
    validateKomaApiUrl(true, url);
    const view = this.views.get(komaId);
    if (!view) {
      throw new Error(`Unknown WebKoma: ${komaId}`);
    }
    view.komaApiEnabled = true;
    view.komaApiPermittedUrl = url;
    if (view.currentUrl === url) {
      void view.wc.executeJavaScript?.(buildKomaApiInjectExpr(view.token))?.catch(() => {});
    }
  }

  disableKomaApi(komaId: string): void {
    const view = this.views.get(komaId);
    if (!view) {
      return;
    }
    view.komaApiEnabled = false;
    view.komaApiPermittedUrl = null;
  }

  isKomaApiPermitted(komaId: string, url: string, isMainFrame = true): boolean {
    const view = this.views.get(komaId);
    if (!view || !isMainFrame || !view.komaApiEnabled) {
      return false;
    }
    return isLocalHtmlUrl(url) && view.komaApiPermittedUrl === url;
  }

  listNotifications(): WebNotification[] {
    return [...this.notifications];
  }

  clearNotifications(): void {
    this.notifications.length = 0;
  }

  unregisterView(komaId: string): void {
    const view = this.views.get(komaId);
    if (view?.wc && typeof view.wc === "object") {
      wcToBridgeManager.delete(view.wc);
    }
    this.views.delete(komaId);
  }

  getDocumentStartScript(wc: unknown, isMainFrame: boolean): string | null {
    if (!isMainFrame || !wc) {
      return null;
    }
    for (const state of this.views.values()) {
      if (state.wc === wc) {
        if (state.currentUrl.toLowerCase().startsWith("devtools:")) {
          return null;
        }
        return [
          buildNotificationInjectExpr(state.token),
          buildWebNavigationInjectExpr(state.token, this.vimiumConfig, state.vimiumOverride),
        ].join(";\n");
      }
    }
    return null;
  }

  attachDocumentStart(
    ses: { registerPreloadScript?: (script: { type: "frame"; filePath: string }) => string },
    ipc: {
      on: (
        channel: string,
        listener: (
          event: {
            sender: { mainFrame?: unknown };
            senderFrame?: unknown;
            returnValue: unknown;
          },
          ...args: unknown[]
        ) => void,
      ) => void;
    },
  ): void {
    if (!registeredSessions.has(ses)) {
      registeredSessions.add(ses);
      ses.registerPreloadScript?.({
        type: "frame",
        filePath: webDocStartPreloadPath(),
      });
    }
    if (!registeredIpcMains.has(ipc)) {
      registeredIpcMains.add(ipc);
      ipc.on(WEB_DOC_START_CHANNEL, (event) => {
        const manager = wcToBridgeManager.get(event.sender);
        const isMainFrame =
          !event.sender.mainFrame ||
          !event.senderFrame ||
          event.senderFrame === event.sender.mainFrame;
        event.returnValue = manager?.getDocumentStartScript(event.sender, isMainFrame) ?? null;
      });
      ipc.on(WEB_ALT_SCROLL_CHANNEL, (event, rawDelta: unknown) => {
        const manager = wcToBridgeManager.get(event.sender);
        if (
          !manager ||
          typeof rawDelta !== "number" ||
          !Number.isFinite(rawDelta) ||
          rawDelta === 0
        ) {
          return;
        }
        const clamped = Math.max(-MAX_ALT_SCROLL_DELTA, Math.min(MAX_ALT_SCROLL_DELTA, rawDelta));
        manager.onAltScroll?.(clamped);
      });
    }
  }

  attachToWebContents(wc: BridgeContents, komaId: string, initialUrl = "about:blank"): void {
    const token = randomBytes(16).toString("hex");
    const state: ViewBridgeState = {
      komaId,
      wc,
      token,
      currentUrl: initialUrl,
      vimiumOverride: "inherit",
      komaApiEnabled: false,
      komaApiPermittedUrl: null,
    };
    this.views.set(komaId, state);
    if (wc && typeof wc === "object") {
      wcToBridgeManager.set(wc, this);
    }

    wc.on?.("did-navigate", (_event: unknown, url: string) => {
      state.currentUrl = url;
      if (state.komaApiEnabled && state.komaApiPermittedUrl !== url) {
        // Revoke Koma API permission as soon as the main frame navigates away.
        state.komaApiEnabled = false;
        state.komaApiPermittedUrl = null;
      }
    });

    wc.on?.("did-finish-load", () => {
      const liveUrl = typeof wc.getURL === "function" ? wc.getURL() : state.currentUrl;
      if (liveUrl) {
        state.currentUrl = liveUrl;
      }
      this.injectDocumentBridges(state);
    });

    wc.on?.("console-message", (details: { message?: string; frame?: unknown }) => {
      const message = typeof details?.message === "string" ? details.message : "";
      if (!message) {
        return;
      }
      const mainFrame = wc.mainFrame;
      const isMainFrame = !mainFrame || !details?.frame || details.frame === mainFrame;
      const liveUrl = typeof wc.getURL === "function" ? wc.getURL() : "";
      if (liveUrl) {
        state.currentUrl = liveUrl;
      }
      this.handleConsoleLine(state, message, isMainFrame);
    });
  }

  handleConsoleLineForTest(komaId: string, message: string, isMainFrame: boolean): boolean {
    const state = this.views.get(komaId);
    if (!state) {
      return false;
    }
    return this.handleConsoleLine(state, message, isMainFrame);
  }

  private injectDocumentBridges(state: ViewBridgeState): void {
    // Do not inject Vimium, notification shims, or Koma API into DevTools frontend pages.
    if (state.currentUrl.toLowerCase().startsWith("devtools:")) {
      return;
    }
    const notifExpr = buildNotificationInjectExpr(state.token);
    void state.wc.executeJavaScript?.(notifExpr)?.catch(() => {});

    const navExpr = buildWebNavigationInjectExpr(
      state.token,
      this.vimiumConfig,
      state.vimiumOverride,
    );
    void state.wc.executeJavaScript?.(navExpr)?.catch(() => {});

    if (this.isKomaApiPermitted(state.komaId, state.currentUrl, true)) {
      const apiExpr = buildKomaApiInjectExpr(state.token);
      void state.wc.executeJavaScript?.(apiExpr)?.catch(() => {});
    }
  }

  private handleConsoleLine(
    state: ViewBridgeState,
    message: string,
    isMainFrame: boolean,
  ): boolean {
    const notification = parseNotificationConsoleLine(
      this.profileKey,
      state.komaId,
      state.token,
      state.currentUrl,
      isMainFrame,
      message,
    );
    if (notification) {
      this.notifications.push(notification);
      this.onNotification?.(notification);
      return true;
    }

    const navPrefix = `${WEB_NAV_MARK}${state.token}:`;
    if (isMainFrame && message.startsWith(navPrefix)) {
      try {
        const raw: unknown = JSON.parse(message.slice(navPrefix.length));
        if (!isObjectRecord(raw)) return false;
        if (typeof raw.action === "string") {
          this.onWebNav?.({
            komaId: state.komaId,
            action: raw.action,
            url: typeof raw.url === "string" ? raw.url : undefined,
            title: typeof raw.title === "string" ? raw.title : undefined,
            focused: typeof raw.focused === "boolean" ? raw.focused : undefined,
          });
          return true;
        }
      } catch {
        return false;
      }
    }

    const apiPrefix = `${KOMA_API_MARK}${state.token}:`;
    if (message.startsWith(apiPrefix)) {
      if (!this.isKomaApiPermitted(state.komaId, state.currentUrl, isMainFrame)) {
        return false;
      }
      try {
        const raw: unknown = JSON.parse(message.slice(apiPrefix.length));
        if (!isObjectRecord(raw)) return false;
        if (
          raw.action === "koma.focus" &&
          typeof raw.komaId === "string" &&
          raw.komaId.length > 0
        ) {
          this.onKomaApi?.({
            kind: "focus-koma",
            callerKomaId: state.komaId,
            targetKomaId: raw.komaId,
          });
          return true;
        }
        if (raw.action === "toast.show" && typeof raw.message === "string") {
          this.onKomaApi?.({
            kind: "show-toast",
            callerKomaId: state.komaId,
            message: raw.message,
            severity: typeof raw.severity === "string" ? raw.severity : "info",
          });
          return true;
        }
      } catch {
        return false;
      }
    }

    return false;
  }
}
