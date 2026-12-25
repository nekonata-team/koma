import { assertNativeContract } from "../src/platform/native.js";
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { createDesktopIpcHandler } from "../src/platform/ipc-handler.js";
import {
  PROTOCOL_VERSION,
  WEB_CONTENT_PREFERENCES,
  type NativeDesktopBridge,
} from "../src/shared/contract.js";

function stubConfig() {
  return {
    defaultGap: 16,
    defaultRadius: 8,
    centerFocused: "never" as const,
    widthStep: 40,
    widthPresets: [0.5, 1],
    webZoom: 1,
    webSearchEngine: "duckduckgo" as const,
    themeAppearance: "dark" as const,
    vimiumEnabled: true,
    vimiumIgnoredHosts: [] as string[],
    vimiumHintCharacters: "",
    workspaceShortcuts: [],
    komaShortcuts: [],
    overviewShortcuts: [],
    terminalCopyOnSelect: false,
    terminalFontFamily: [] as string[],
    terminalFontFamilyBold: [] as string[],
    terminalFontSize: 13,
    terminalCellHeightScale: 1,
    terminalCellHeightPixels: 0,
    terminalLigatures: true,
    shortcutHelp: [] as string[],
  };
}

function createSpyBridge() {
  let calls = 0;
  const bridge: NativeDesktopBridge = {
    desktopInfo() {
      calls += 1;
      return {
        appName: "Koma",
        version: "0.12.0",
        protocolVersion: PROTOCOL_VERSION,
        platform: "macos",
        defaultGap: 16,
        defaultRadius: 8,
      };
    },
    ping(message: string) {
      calls += 1;
      return { echo: message, protocolVersion: PROTOCOL_VERSION };
    },
    validateProfileId(raw: string) {
      calls += 1;
      return { valid: raw.trim() === "work", normalized: "work" };
    },
    validateKomaId(raw: string) {
      calls += 1;
      return { valid: true, normalized: raw };
    },
    startDesktopSession() {
      calls += 1;
      return {
        status: "started",
        sessionId: "default",
        isPrivate: false,
        profileId: "default",
        stateDir: "/tmp/default",
        userDataDir: "/tmp/default/electron-user-data",
        webPartition: "persist:koma-profile-default",
        socketPath: "/tmp/default/koma.sock",
        warnings: [],
        restoredTerminals: [],
        config: stubConfig(),
      };
    },
    pollDesktopEvents() {
      calls += 1;
      return {
        focusWindow: false,
        stateChanged: false,
        configReloaded: false,
        handledRequests: 0,
        terminalLaunches: [],
        terminalRequests: [],
        webRequests: [],
      };
    },
    resolveDesktopIpcRequest() {
      calls += 1;
      return true;
    },
    reloadDesktopConfig() {
      calls += 1;
      return stubConfig();
    },
    getDesktopWorkspace() {
      calls += 1;
      return {
        mode: "content-input",
        activeSheetIndex: 0,
        sheets: [],
        presets: [],
        drawer: [],
        notifications: [],
        unreadNotificationCount: 0,
        statuses: [],
        config: stubConfig(),
      };
    },
    openDesktopWorkspace: () => Promise.resolve(),
    getDesktopPaletteCandidates() {
      calls += 1;
      return [];
    },
    executeDesktopCommand() {
      calls += 1;
      return {
        terminalLaunches: [],
        snapshot: {
          mode: "content-input",
          activeSheetIndex: 0,
          sheets: [],
          presets: [],
          drawer: [],
          notifications: [],
          unreadNotificationCount: 0,
          statuses: [],
          config: stubConfig(),
        },
      };
    },
    resolveDesktopWebUrl(input: string) {
      return input;
    },
    updateDesktopWebUrl() {
      calls += 1;
      return true;
    },
    shutdownDesktopSession() {
      calls += 1;
      return true;
    },
  };
  return {
    bridge,
    getCallCount: () => calls,
    resetCallCount: () => {
      calls = 0;
    },
  };
}

void describe("Desktop IPC trust boundary", () => {
  const localUrl = "file:///app/dist/src/renderer/overlay.html";
  const stripUrl = "file:///app/dist/src/renderer/strip.html";
  const mainFrame = { url: localUrl };
  const mainWebContents = { mainFrame };

  void it("rejects calls from an external page without side effects", () => {
    const spy = createSpyBridge();
    const handle = createDesktopIpcHandler({
      mainWebContents,
      expectedUiUrl: localUrl,
      native: spy.bridge,
    });

    assert.throws(
      () =>
        handle(
          {
            sender: { mainFrame: { url: "https://example.com/" } },
            senderFrame: { url: "https://example.com/" },
          },
          "get-info",
        ),
      /untrusted sender/,
    );
    assert.equal(spy.getCallCount(), 0);
  });

  void it("rejects calls from a child subframe without side effects", () => {
    const spy = createSpyBridge();
    const handle = createDesktopIpcHandler({
      mainWebContents,
      expectedUiUrl: localUrl,
      native: spy.bridge,
    });

    assert.throws(
      () =>
        handle(
          {
            sender: mainWebContents,
            senderFrame: { url: localUrl },
          },
          "ping",
          "hello",
        ),
      /untrusted sender/,
    );
    assert.equal(spy.getCallCount(), 0);
  });

  void it("rejects invalid KomaId and unknown operations without side effects", () => {
    const spy = createSpyBridge();
    const handle = createDesktopIpcHandler({
      mainWebContents,
      expectedUiUrl: localUrl,
      native: spy.bridge,
    });

    for (const badId of ["", "../etc", "koma id", "-leading", "a".repeat(65)]) {
      assert.throws(
        () =>
          handle({ sender: mainWebContents, senderFrame: mainFrame }, "validate-koma-id", badId),
        /invalid KomaId format/,
      );
    }

    assert.throws(
      () => handle({ sender: mainWebContents, senderFrame: mainFrame }, "shell-exec", "rm -rf /"),
      /Unknown IPC operation/,
    );
    assert.equal(spy.getCallCount(), 0);
  });

  void it("allows valid operations from the trusted local UI mainFrame", () => {
    const spy = createSpyBridge();
    const handle = createDesktopIpcHandler({
      mainWebContents,
      expectedUiUrl: localUrl,
      native: spy.bridge,
    });

    const info = handle({ sender: mainWebContents, senderFrame: mainFrame }, "get-info");
    assert.deepEqual(info, {
      appName: "Koma",
      version: "0.12.0",
      protocolVersion: PROTOCOL_VERSION,
      platform: "macos",
      defaultGap: 16,
      defaultRadius: 8,
    });

    const pong = handle({ sender: mainWebContents, senderFrame: mainFrame }, "ping", "ok");
    assert.deepEqual(pong, { echo: "ok", protocolVersion: PROTOCOL_VERSION });

    const validId = handle(
      { sender: mainWebContents, senderFrame: mainFrame },
      "validate-koma-id",
      "koma_1-abc",
    );
    assert.deepEqual(validId, { valid: true, normalized: "koma_1-abc" });

    assert.equal(spy.getCallCount(), 3);
  });

  void it("accepts overlay bounds only from the local controller", () => {
    const accepted: unknown[] = [];
    const handle = createDesktopIpcHandler({
      mainWebContents,
      expectedUiUrl: localUrl,
      native: createSpyBridge().bridge,
      onOverlay: (state) => accepted.push(state),
    });
    const sender = { sender: mainWebContents, senderFrame: mainFrame };
    const state = {
      modal: false,
      overview: false,
      widthMode: false,
      toastWidth: 50,
      toastHeight: 16,
    };
    assert.throws(
      () => handle({ ...sender, senderFrame: { url: localUrl } }, "set-overlay", state),
      /untrusted sender/,
    );
    assert.throws(
      () => handle(sender, "set-overlay", { ...state, toastWidth: Infinity }),
      /Invalid overlay/,
    );
    handle(sender, "set-overlay", state);
    assert.deepEqual(accepted, [state]);
  });

  void it("accepts bounded terminal input only from the active Sheet main frame", () => {
    const strip = { mainFrame: { url: stripUrl } };
    const outgoingStrip = { mainFrame: { url: stripUrl } };
    const accepted: unknown[] = [];
    const handle = createDesktopIpcHandler({
      mainWebContents,
      expectedUiUrl: localUrl,
      native: createSpyBridge().bridge,
      activeStrip: () => strip,
      allStrips: () => [strip, outgoingStrip],
      onTerminalSurface: (id, action) => {
        accepted.push([id, action]);
      },
    });
    const sender = { sender: strip, senderFrame: strip.mainFrame };
    const outgoingSender = { sender: outgoingStrip, senderFrame: outgoingStrip.mainFrame };
    const grid = { kind: "resize", cols: 80, rows: 24, cellPxW: 8, cellPxH: 18 };
    assert.throws(
      () =>
        handle({ ...sender, senderFrame: { url: localUrl } }, "terminal-surface", "koma-1", grid),
      /untrusted sender/,
    );
    assert.throws(
      () => handle(sender, "terminal-surface", "koma-1", { ...grid, rows: 65535 }),
      /Invalid terminal grid/,
    );
    assert.deepEqual(accepted, []);
    assert.throws(
      () =>
        handle(
          { sender: mainWebContents, senderFrame: mainFrame },
          "terminal-surface",
          "koma-1",
          grid,
        ),
      /active Sheet/,
    );
    handle(sender, "terminal-surface", "koma-1", grid);
    handle(outgoingSender, "terminal-surface", "koma-2", grid);
    handle(outgoingSender, "terminal-surface", "koma-2", { kind: "text", text: "ignored" });
    assert.deepEqual(accepted, [
      ["koma-1", grid],
      ["koma-2", grid],
    ]);
  });

  void it("enforces sandbox and contextIsolation for web content", () => {
    assert.equal(WEB_CONTENT_PREFERENCES.sandbox, true);
    assert.equal(WEB_CONTENT_PREFERENCES.contextIsolation, true);
    assert.equal(WEB_CONTENT_PREFERENCES.nodeIntegration, false);
    assert.equal(WEB_CONTENT_PREFERENCES.webSecurity, true);
  });

  void it("verifies native addon contract and protocol version", () => {
    const spy = createSpyBridge();
    const verified = assertNativeContract(spy.bridge);
    assert.equal(verified.ping("ok").echo, "ok");
    assert.throws(
      () =>
        assertNativeContract({
          ...spy.bridge,
          desktopInfo: () => ({ protocolVersion: PROTOCOL_VERSION }),
        }),
      /result from desktopInfo/,
    );
    assert.throws(
      () =>
        assertNativeContract({
          ...spy.bridge,
          desktopInfo: () => ({
            ...spy.bridge.desktopInfo(),
            protocolVersion: PROTOCOL_VERSION + 1,
          }),
        }),
      /protocol mismatch/,
    );
    assert.throws(() => assertNativeContract({}), /missing required export/);
  });

  void it("checks native arguments and nested or asynchronous results", async () => {
    const { bridge } = createSpyBridge();
    const checked = assertNativeContract({
      ...bridge,
      getDesktopWorkspace: () => ({ ...bridge.getDesktopWorkspace("s"), sheets: [{ id: 123 }] }),
      openDesktopWorkspace: () => Promise.resolve("unexpected"),
    });
    assert.throws(
      () => Reflect.apply(checked.ping.bind(checked), undefined, [42]),
      /arguments for ping/,
    );
    assert.throws(
      () => Reflect.apply(checked.ping.bind(checked), undefined, []),
      /arguments for ping/,
    );
    assert.throws(
      () => Reflect.apply(checked.ping.bind(checked), undefined, ["ok", true]),
      /arguments for ping/,
    );
    assert.throws(() => checked.getDesktopWorkspace("s"), /result from getDesktopWorkspace/);
    await assert.rejects(
      checked.openDesktopWorkspace("s", "new"),
      /result from openDesktopWorkspace/,
    );
  });
});
