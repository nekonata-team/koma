import { isObjectRecord } from "../src/shared/record.js";
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, it } from "node:test";
import {
  WEB_ALT_SCROLL_CHANNEL,
  WebBridgeManager,
  isEffectiveVimiumEnabled,
  isLocalHtmlUrl,
  parseNotificationConsoleLine,
  routeWebNavEvent,
  type WebNavUiActionKind,
} from "../src/features/web/web-bridges.main.js";
import { WebPermissionManager } from "../src/features/web/web-permissions.main.js";
import { KomaId } from "../src/shared/contract.js";

const komaA = KomaId("koma-a");
const komaB = KomaId("koma-b");
const web1 = KomaId("web-1");
const k1 = KomaId("k1");
const w1 = KomaId("w1");
const dt1 = KomaId("dt-1");

const tempDirs: string[] = [];

function makeTempDir(prefix: string): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    assert.ok(dir);
    rmSync(dir, { recursive: true, force: true });
  }
});

void describe("WebPermissionManager (Profile / Private isolation)", () => {
  void it("starts without grants when the permission store is malformed", () => {
    const stateDir = makeTempDir("koma-web-invalid-");
    writeFileSync(join(stateDir, "site_permissions.json"), "{ invalid");
    const manager = new WebPermissionManager({ stateDir });
    assert.equal(manager.getStoredPermission("https://app.test", "geolocation"), null);
  });

  void it("checks microphone and camera grants independently", () => {
    const manager = new WebPermissionManager({ isPrivate: true, stateDir: undefined });
    const origin = "https://call.example.test";
    manager.setStoredPermission(origin, ["microphone"], true);
    manager.setStoredPermission(origin, ["camera"], false);
    let check!: NonNullable<Parameters<Electron.Session["setPermissionCheckHandler"]>[0]>;
    manager.attachToSession({
      setPermissionCheckHandler: (handler: typeof check) => {
        check = handler;
      },
    });
    assert.equal(check(null, "media", origin, { isMainFrame: true, mediaType: "audio" }), true);
    assert.equal(check(null, "media", origin, { isMainFrame: true, mediaType: "video" }), false);
    assert.equal(check(null, "media", origin, { isMainFrame: true, mediaType: "unknown" }), false);
  });

  void it("resets only the selected origin and permission, including after restart", async () => {
    const stateDir = makeTempDir("koma-reset-");
    const origin = "https://call.example.test";
    const other = origin + ":8443";
    const manager = new WebPermissionManager({ stateDir });
    manager.setStoredPermission(origin, ["camera"], false);
    manager.setStoredPermission(origin, ["microphone"], true);
    manager.setStoredPermission(other, ["camera"], true);
    manager.resetStoredPermission(origin, "camera");

    let prompts = 0;
    const restarted = new WebPermissionManager({
      stateDir,
      onPrompt: () => {
        prompts++;
        return true;
      },
    });
    const camera = { mediaTypes: ["video"] };
    assert.equal(restarted.getStoredPermission(origin, "media", camera), null);
    assert.equal(restarted.getStoredPermission(origin, "media", { mediaTypes: ["audio"] }), true);
    assert.equal(restarted.getStoredPermission(other, "media", camera), true);
    assert.equal(await restarted.requestPermission(origin + "/room", "media", camera), true);
    assert.equal(prompts, 1);
  });

  void it("isolates permissions between Profile A, Profile B, and Private without disk leakage", async () => {
    const dirA = makeTempDir("koma-web-prof-a-");
    const dirB = makeTempDir("koma-web-prof-b-");
    const privateDir = makeTempDir("koma-web-priv-");

    const managerA = new WebPermissionManager({
      stateDir: dirA,
      isPrivate: false,
      onPrompt: () => true,
    });
    const managerB = new WebPermissionManager({
      stateDir: dirB,
      isPrivate: false,
      onPrompt: () => false,
    });
    const managerPrivate = new WebPermissionManager({
      stateDir: privateDir,
      isPrivate: true,
      onPrompt: () => true,
    });

    const origin = "https://meet.example.test";
    assert.equal(
      await managerA.requestPermission(origin, "media", { mediaTypes: ["video", "audio"] }),
      true,
    );
    assert.equal(await managerA.requestPermission(origin, "geolocation"), true);
    assert.equal(await managerA.requestPermission(origin, "display-capture"), true);

    assert.equal(managerA.getStoredPermission(origin, "media", { mediaTypes: ["video"] }), true);
    assert.equal(managerA.getStoredPermission(origin, "geolocation"), true);
    assert.equal(managerA.getStoredPermission(origin, "display-capture"), true);
    assert.equal(managerA.checkPermission(origin, "media", { mediaTypes: ["video"] }), true);
    assert.equal(managerA.checkPermission(origin, "geolocation"), true);
    assert.equal(managerA.checkPermission(origin, "display-capture"), true);

    // Profile B must not inherit Profile A's permissions.
    // Undecided managed permissions pass checkPermission (to avoid reporting "denied" before prompt),
    // while explicit denial blocks subsequent checks.
    assert.equal(managerB.getStoredPermission(origin, "media", { mediaTypes: ["video"] }), null);
    assert.equal(managerB.checkPermission(origin, "media", { mediaTypes: ["video"] }), true);
    assert.equal(await managerB.requestPermission(origin, "geolocation"), false);
    assert.equal(managerB.getStoredPermission(origin, "geolocation"), false);
    assert.equal(managerB.checkPermission(origin, "geolocation"), false);
    managerB.resetStoredPermission(origin, "geolocation");
    assert.equal(
      new WebPermissionManager({ stateDir: dirB }).getStoredPermission(origin, "geolocation"),
      null,
    );
    assert.equal(
      new WebPermissionManager({ stateDir: dirA }).getStoredPermission(origin, "geolocation"),
      true,
    );

    // Reloading Profile A from disk restores persisted permissions.
    const reloadedA = new WebPermissionManager({ stateDir: dirA, isPrivate: false });
    assert.equal(reloadedA.getStoredPermission(origin, "media", { mediaTypes: ["audio"] }), true);
    assert.equal(reloadedA.getStoredPermission(origin, "display-capture"), true);

    const savedJson: unknown = JSON.parse(
      readFileSync(join(dirA, "site_permissions.json"), "utf8"),
    );
    assert.ok(isObjectRecord(savedJson) && savedJson[origin]);

    // Private mode keeps permissions in memory only and never writes to disk.
    assert.equal(await managerPrivate.requestPermission(origin, "geolocation"), true);
    assert.equal(managerPrivate.getStoredPermission(origin, "geolocation"), true);
    managerPrivate.resetStoredPermission(origin, "geolocation");
    assert.equal(managerPrivate.getStoredPermission(origin, "geolocation"), null);
    assert.equal(existsSync(join(privateDir, "site_permissions.json")), false);

    // Unknown / other permissions are never persisted.
    assert.equal(await managerA.requestPermission(origin, "unknown-feature"), false);
    assert.equal(managerA.checkPermission(origin, "unknown-feature"), false);

    // Known device feature prompts temporarily without persisting to disk.
    assert.equal(await managerA.requestPermission(origin, "clipboard-read"), true);
    assert.equal(managerA.checkPermission(origin, "clipboard-read"), false);
    assert.equal(managerB.requestPermission(origin, "clipboard-read").constructor, Promise);
    assert.equal(await managerB.requestPermission(origin, "clipboard-read"), false);

    // Local network and loopback permissions stay separate, persist per origin, and stay isolated across Profiles.
    assert.equal(managerA.getStoredPermission(origin, "loopback-network"), null);
    assert.equal(managerA.checkPermission(origin, "loopback-network"), true);
    assert.equal(await managerA.requestPermission(origin, "loopback-network"), true);
    assert.equal(managerA.getStoredPermission(origin, "loopback-network"), true);
    assert.equal(managerA.getStoredPermission(origin, "local-network"), null);
    assert.equal(managerA.getStoredPermission(origin, "local-network-access"), null);
    assert.equal(managerB.getStoredPermission(origin, "loopback-network"), null);
    assert.equal(await managerB.requestPermission(origin, "loopback-network"), false);
    assert.equal(managerB.checkPermission(origin, "loopback-network"), false);
    assert.equal(managerB.checkPermission(origin, "local-network-access"), false);
    assert.equal(managerB.checkPermission(origin, "local-network"), true);
    const reloadedLocalNetworkA = new WebPermissionManager({ stateDir: dirA, isPrivate: false });
    assert.equal(reloadedLocalNetworkA.getStoredPermission(origin, "loopback-network"), true);
    assert.equal(reloadedLocalNetworkA.getStoredPermission(origin, "local-network"), null);
  });

  void it("auto-grants clipboard-sanitized-write without prompting while still requiring a valid origin", async () => {
    let prompts = 0;
    const manager = new WebPermissionManager({
      isPrivate: true,
      onPrompt: () => {
        prompts++;
        return false;
      },
    });
    const origin = "https://docs.example.test";
    assert.equal(manager.checkPermission(origin, "clipboard-sanitized-write"), true);
    assert.equal(await manager.requestPermission(origin, "clipboard-sanitized-write"), true);
    assert.equal(prompts, 0);
    assert.equal(manager.getStoredPermission(origin, "clipboard-sanitized-write"), null);

    // Invalid or opaque origins are still denied.
    assert.equal(manager.checkPermission("null", "clipboard-sanitized-write"), false);
    assert.equal(
      await manager.requestPermission("about:blank", "clipboard-sanitized-write"),
      false,
    );
    assert.equal(prompts, 0);

    // Clipboard read still prompts and is never auto-granted.
    assert.equal(manager.checkPermission(origin, "clipboard-read"), false);
    assert.equal(await manager.requestPermission(origin, "clipboard-read"), false);
    assert.equal(prompts, 1);
  });

  void it("leaves a permission undecided when its requester disappears", async () => {
    let resolvePrompt!: (answer: boolean | null) => void;
    const confirmation = new Promise<boolean | null>((resolve) => {
      resolvePrompt = resolve;
    });
    const manager = new WebPermissionManager({
      isPrivate: true,
      onPrompt: () => confirmation,
    });
    const origin = "https://example.test";
    const permission = manager.requestPermission(origin, "geolocation");

    resolvePrompt(null);
    assert.equal(await permission, false);
    assert.equal(manager.getStoredPermission(origin, "geolocation"), null);
  });

  void it("answers Electron once when the authentication prompt throws", async () => {
    const wc = new EventEmitter();
    const manager = new WebPermissionManager({
      isPrivate: true,
      onAuthRequest: () => {
        throw new Error("Prompt unavailable");
      },
    });
    manager.attachToWebContents(wc, KomaId("web"));
    const replies: string[][] = [];
    wc.emit(
      "login",
      { preventDefault() {} },
      { url: "https://example.test" },
      { host: "example.test" },
      (...credentials: string[]) => replies.push(credentials),
    );
    await Promise.resolve();
    assert.deepEqual(replies, [[]]);
  });

  void it("does not show progress when the save dialog is cancelled", () => {
    const session = new EventEmitter();
    const updates: string[] = [];
    new WebPermissionManager({
      isPrivate: true,
      onDownloadUpdate: ({ state }) => updates.push(state),
    }).attachToSession(session);
    const item = Object.assign(new EventEmitter(), { getSavePath: () => "" });
    session.emit("will-download", {}, item, {});
    item.emit("updated", {}, "progressing");
    item.emit("done", {}, "cancelled");
    assert.deepEqual(updates, []);
  });
});

void describe("WebBridgeManager (Vimium, Profile Notifications, Koma API)", () => {
  void it("evaluates Vimium ignoredHosts and per-Koma overrides", () => {
    const config = {
      enabled: true,
      ignoredHosts: ["docs.example.test", "*.internal.test"],
      hintCharacters: "sadfjklewcmpgh",
    };

    assert.equal(isEffectiveVimiumEnabled("https://news.example.test/", config, "inherit"), true);
    assert.equal(isEffectiveVimiumEnabled("https://docs.example.test/", config, "inherit"), false);
    assert.equal(
      isEffectiveVimiumEnabled("https://sub.docs.example.test/", config, "inherit"),
      false,
    );
    assert.equal(
      isEffectiveVimiumEnabled("https://sub.docs.example.test./", config, "inherit"),
      false,
    );
    assert.equal(isEffectiveVimiumEnabled("https://app.internal.test/", config, "inherit"), false);
    assert.equal(isEffectiveVimiumEnabled("https://docs.example.test/", config, "enabled"), true);
    assert.equal(isEffectiveVimiumEnabled("https://news.example.test/", config, "disabled"), false);
  });

  void it("isolates notifications per Profile and rejects forged/subframe/cross-origin payloads", () => {
    const profileA = new WebBridgeManager({ profileKey: "profile-a" });
    const profileB = new WebBridgeManager({ profileKey: "profile-b" });

    const wcA = { on: () => {}, executeJavaScript: () => Promise.resolve(), mainFrame: {} };
    const wcB = { on: () => {}, executeJavaScript: () => Promise.resolve(), mainFrame: {} };

    profileA.attachToWebContents(wcA, komaA, "https://chat.example.test/room");
    profileB.attachToWebContents(wcB, komaB, "https://chat.example.test/room");

    const valid = parseNotificationConsoleLine(
      "profile-a",
      komaA,
      "tok123",
      "https://chat.example.test/room",
      true,
      '__KOMA_WEB_NOTIFICATION__:tok123:{"origin":"https://chat.example.test","title":"Ping\\u000a","body":"Hi"}',
    );
    assert.deepEqual(valid, {
      profileKey: "profile-a",
      komaId: "koma-a",
      title: "chat.example.test — Ping",
      body: "Hi",
    });

    // Subframe, cross-origin, and file:// are rejected.
    assert.equal(
      parseNotificationConsoleLine(
        "profile-a",
        komaA,
        "tok123",
        "https://chat.example.test/room",
        false,
        '__KOMA_WEB_NOTIFICATION__:tok123:{"origin":"https://chat.example.test","title":"Ping","body":"Hi"}',
      ),
      null,
    );
    assert.equal(
      parseNotificationConsoleLine(
        "profile-a",
        komaA,
        "tok123",
        "https://evil.example.test/",
        true,
        '__KOMA_WEB_NOTIFICATION__:tok123:{"origin":"https://chat.example.test","title":"Ping","body":"Hi"}',
      ),
      null,
    );
    assert.equal(
      parseNotificationConsoleLine(
        "profile-a",
        komaA,
        "tok123",
        "file:///tmp/page.html",
        true,
        '__KOMA_WEB_NOTIFICATION__:tok123:{"origin":"file://","title":"Ping","body":"Hi"}',
      ),
      null,
    );

    assert.equal(profileA.listNotifications().length, 0);
    assert.equal(profileB.listNotifications().length, 0);
  });

  void it("enforces Koma API local-HTML restriction, main-frame check, and post-navigation revocation", () => {
    assert.equal(isLocalHtmlUrl("file:///tmp/panel.html"), true);
    assert.equal(isLocalHtmlUrl("file:///tmp/panel.HTM?x=1"), true);
    assert.equal(isLocalHtmlUrl("https://example.test/panel.html"), false);
    assert.equal(isLocalHtmlUrl("file:///tmp/data.json"), false);

    const listeners = new EventEmitter();
    let injectedScript = "";
    const wc = {
      mainFrame: { id: 1 },
      on: listeners.on.bind(listeners),
      executeJavaScript: (code: string) => {
        injectedScript = code;
        return Promise.resolve();
      },
      getURL: () => "file:///tmp/panel.html",
    };

    const apiEvents: unknown[] = [];
    const bridge = new WebBridgeManager({
      profileKey: "default",
      onKomaApi: (ev) => apiEvents.push(ev),
    });
    bridge.attachToWebContents(wc, web1, "file:///tmp/panel.html");

    assert.throws(() => bridge.enableKomaApi(web1, "https://example.test/panel.html"));
    assert.equal(bridge.isKomaApiPermitted(web1, "file:///tmp/panel.html", true), false);

    bridge.enableKomaApi(web1, "file:///tmp/panel.html");
    assert.equal(bridge.isKomaApiPermitted(web1, "file:///tmp/panel.html", true), true);
    assert.equal(bridge.isKomaApiPermitted(web1, "file:///tmp/panel.html", false), false);

    // Koma API focus accepts valid KomaId targets and rejects malformed ones.
    const tokenMatch = /__KOMA_API__:([0-9a-f]+):/.exec(injectedScript);
    assert.ok(tokenMatch?.[1], "expected injected Koma API token");
    const apiPrefix = `__KOMA_API__:${tokenMatch[1]}:`;
    assert.equal(
      bridge.handleConsoleLineForTest(
        web1,
        `${apiPrefix}${JSON.stringify({ action: "koma.focus", komaId: "../bad" })}`,
        true,
      ),
      false,
    );
    assert.equal(
      bridge.handleConsoleLineForTest(
        web1,
        `${apiPrefix}${JSON.stringify({ action: "koma.focus", komaId: "koma-2" })}`,
        true,
      ),
      true,
    );
    assert.deepEqual(apiEvents, [
      { kind: "focus-koma", callerKomaId: web1, targetKomaId: "koma-2" },
    ]);

    // Post-navigation revocation: navigating to other.html revokes Koma API permission immediately.
    listeners.emit("did-navigate", {}, "file:///tmp/other.html");
    assert.equal(bridge.isKomaApiPermitted(web1, "file:///tmp/other.html", true), false);
    assert.equal(bridge.isKomaApiPermitted(web1, "file:///tmp/panel.html", true), false);
    assert.equal(apiEvents.length, 1);
  });

  void it("routes WebNav actions, guards duplicate notification injection, and clamps Alt+wheel IPC", () => {
    const calls: string[] = [];
    const uiActions: WebNavUiActionKind[] = [];
    const deps = {
      createWebKoma: (opener: string, url: string, fg: boolean) =>
        calls.push(`create:${opener}:${url}:${String(fg)}`),
      navigateWebKoma: (id: string, url: string) => calls.push(`nav:${id}:${url}`),
      closeKoma: (id: string) => calls.push(`close:${id}`),
      reopenClosedKoma: () => calls.push("reopen"),
      duplicateFocusedKoma: () => calls.push("dup"),
      focusRelativeKoma: (delta: number) => calls.push(`focusRel:${String(delta)}`),
      toggleOverview: () => calls.push("overview"),
      copyText: (text: string) => calls.push(`copy:${text}`),
      readClipboardText: () => "example.com",
      resolveWebUrl: (input: string) => "https://" + input,
      toast: (msg: string) => calls.push(`toast:${msg}`),
      onUiAction: (action: WebNavUiActionKind) => uiActions.push(action),
    };

    assert.equal(
      routeWebNavEvent(
        { komaId: k1, action: "openKoma", url: "https://a.test", focused: false },
        deps,
      ),
      true,
    );
    assert.equal(
      routeWebNavEvent(
        { komaId: k1, action: "copyMarkdownLink", title: "My [Title]", url: "https://a.test" },
        deps,
      ),
      true,
    );
    assert.equal(routeWebNavEvent({ komaId: k1, action: "pasteURL" }, deps), true);
    assert.equal(routeWebNavEvent({ komaId: k1, action: "removeKoma" }, deps), true);
    assert.equal(routeWebNavEvent({ komaId: k1, action: "openPalette" }, deps), true);
    assert.equal(routeWebNavEvent({ komaId: k1, action: "copySheetID" }, deps), true);
    assert.deepEqual(calls, [
      "create:k1:https://a.test:false",
      "copy:[My \\[Title\\]](https://a.test)",
      "toast:Markdown link copied",
      "nav:k1:https://example.com",
      "close:k1",
    ]);
    assert.deepEqual(uiActions, ["open-palette", "copy-sheet-id"]);
    calls.length = 0;
    routeWebNavEvent(
      { komaId: k1, action: "pasteURLInNewKoma" },
      {
        ...deps,
        resolveWebUrl: () => {
          throw new Error("Invalid URL");
        },
      },
    );
    assert.deepEqual(calls, ["toast:Invalid URL"]);

    const scrolls: number[] = [];
    type FakeIpcEvent = {
      sender: { mainFrame?: unknown };
      senderFrame?: unknown;
      returnValue: unknown;
    };
    const handlers = new Map<string, (event: FakeIpcEvent, ...args: unknown[]) => void>();
    const ipc = {
      on: (channel: string, listener: (event: FakeIpcEvent, ...args: unknown[]) => void) => {
        handlers.set(channel, listener);
      },
    };
    const bridge = new WebBridgeManager({
      profileKey: "default",
      onAltScroll: (delta) => scrolls.push(delta),
    });
    const wc = { mainFrame: { id: 1 }, on: () => {}, executeJavaScript: () => Promise.resolve() };
    bridge.attachDocumentStart({}, ipc);
    bridge.attachToWebContents(wc, w1, "https://example.test/");

    const script = bridge.getDocumentStartScript(wc, true);
    assert.ok(script?.includes("__komaNotificationsInstalled"));

    const altScroll = handlers.get(WEB_ALT_SCROLL_CHANNEL);
    assert.ok(altScroll);
    altScroll({ sender: {}, returnValue: undefined }, 120); // unregistered sender ignored
    altScroll({ sender: wc, returnValue: undefined }, Number.NaN); // non-finite ignored
    altScroll({ sender: wc, returnValue: undefined }, 5000); // clamped to 2000
    altScroll({ sender: wc, returnValue: undefined }, -64);
    assert.deepEqual(scrolls, [2000, -64]);

    // DevTools pages must not receive document-start or did-finish-load bridges (e.g. Vimium).
    const dtListeners = new EventEmitter();
    const injected: string[] = [];
    const dtWc = {
      mainFrame: { id: 2 },
      on: dtListeners.on.bind(dtListeners),
      executeJavaScript: (expr: string) => {
        injected.push(expr);
        return Promise.resolve();
      },
      getURL: () => "devtools://devtools/bundled/devtools_app.html",
    };
    bridge.attachToWebContents(dtWc, dt1, "devtools://devtools/bundled/devtools_app.html");
    assert.equal(bridge.getDocumentStartScript(dtWc, true), null);
    dtListeners.emit("did-finish-load");
    assert.deepEqual(injected, []);
  });
});
