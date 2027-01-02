import {
  PROTOCOL_VERSION,
  type DesktopStartOptions,
  type NativeDesktopBridge,
} from "../../src/platform/contract.js";

export function stubConfig(gap = 16) {
  return {
    defaultGap: gap,
    defaultRadius: 8,
    centerFocused: "never" as const,
    webZoom: 1,
    webSearchEngine: "duckduckgo" as const,
    themeAppearance: "system" as const,
    vimiumEnabled: true,
    vimiumIgnoredHosts: [] as string[],
    vimiumHintCharacters: "",
    cacheThumbnails: true,
    workspaceShortcuts: [],
    komaShortcuts: [],
    overviewShortcuts: [],
    widthShortcuts: [],
    terminalCopyOnSelect: false,
    terminalFontFamily: [] as string[],
    terminalFontFamilyBold: [] as string[],
    terminalFontSize: 13,
    terminalCellHeightScale: 1,
    terminalCellHeightPixels: 0,
    terminalLigatures: true,
    actionLabels: {},
    shortcutHelp: [] as string[],
  };
}

export function createFakeNativeBridge() {
  const activeProfiles = new Set<string>();
  const pendingFocus = new Set<string>();
  const shutdownCalls: string[] = [];
  let configFail = false;
  let gap = 16;

  const bridge: NativeDesktopBridge = {
    desktopInfo() {
      return {
        appName: "Koma",
        version: "0.12.0",
        protocolVersion: PROTOCOL_VERSION,
        platform: "macos",
        defaultGap: gap,
        defaultRadius: 8,
      };
    },
    ping(message: string) {
      return { echo: message, protocolVersion: PROTOCOL_VERSION };
    },
    validateProfileId(raw: string) {
      return { valid: true, normalized: raw.trim().toLowerCase() };
    },
    validateKomaId(raw: string) {
      return { valid: true, normalized: raw.trim() };
    },
    startDesktopSession(options: DesktopStartOptions) {
      if (options.private) {
        const sessionId = `private-${Math.random().toString(36).slice(2, 8)}`;
        return {
          status: "started",
          sessionId,
          isPrivate: true,
          userDataDir: `/tmp/${sessionId}`,
          webPartition: `koma-private-${sessionId}`,
          socketPath: `/tmp/${sessionId}.sock`,
          warnings: [],
          restoredTerminals: [],
          config: stubConfig(gap),
        };
      }
      const id = options.profile ?? "default";
      if (activeProfiles.has(id)) {
        pendingFocus.add(id);
        return {
          status: "delegated",
          sessionId: id,
          isPrivate: false,
          profileId: id,
          userDataDir: "",
          webPartition: "",
          socketPath: `/tmp/profiles/${id}/koma.sock`,
          warnings: [],
          restoredTerminals: [],
          config: stubConfig(gap),
        };
      }
      activeProfiles.add(id);
      return {
        status: "started",
        sessionId: id,
        isPrivate: false,
        profileId: id,
        stateDir: `/tmp/profiles/${id}`,
        userDataDir: `/tmp/profiles/${id}/electron-user-data`,
        webPartition: `persist:koma-profile-${id}`,
        socketPath: `/tmp/profiles/${id}/koma.sock`,
        warnings: [],
        restoredTerminals: [],
        config: stubConfig(gap),
      };
    },
    pollDesktopEvents(sessionId: string) {
      const focusWindow = pendingFocus.delete(sessionId);
      return {
        focusWindow,
        stateChanged: false,
        configReloaded: false,
        handledRequests: focusWindow ? 1 : 0,
        terminalLaunches: [],
        terminalRequests: [],
        webRequests: [],
      };
    },
    resolveDesktopIpcRequest() {
      return true;
    },
    reloadDesktopConfig() {
      if (configFail) {
        throw new Error("Invalid config.toml syntax");
      }
      return stubConfig(gap);
    },
    getDesktopWorkspace() {
      return {
        mode: "content-input",
        activeSheetIndex: 0,
        sheets: [],
        drawer: [],
        notifications: [],
        statuses: [],
        config: stubConfig(gap),
      };
    },
    openDesktopWorkspace: () => Promise.resolve(),
    getDesktopPaletteCandidates() {
      return [];
    },
    executeDesktopCommand() {
      return {
        status: "ok",
        terminalLaunches: [],
        snapshot: {
          mode: "content-input",
          activeSheetIndex: 0,
          sheets: [],
          drawer: [],
          notifications: [],
          statuses: [],
          config: stubConfig(gap),
        },
      };
    },
    buildDesktopSearchUrl(_engine: string, query: string) {
      return `https://duckduckgo.com/?q=${encodeURIComponent(query)}`;
    },
    isExternalAppUrl() {
      return false;
    },
    isLocalHtmlUrl() {
      return false;
    },
    isSupportedNavigationScheme() {
      return true;
    },
    parseWebNotificationLine() {
      return null;
    },
    resolveDesktopWebUrl(input: string) {
      return input;
    },
    updateDesktopWebUrl() {
      return true;
    },
    installAltScrollMonitor() {
      return false;
    },
    setAltScrollMonitorEnabled() {},
    nextAltScrollDelta() {
      return Promise.resolve(null);
    },
    uninstallAltScrollMonitor() {},
    shutdownDesktopSession(sessionId: string) {
      shutdownCalls.push(sessionId);
      return activeProfiles.delete(sessionId);
    },
  };

  return {
    bridge,
    shutdownCalls,
    setConfigFailure: (fail: boolean) => {
      configFail = fail;
    },
    setGap: (next: number) => {
      gap = next;
    },
  };
}
