import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { describe, it } from "node:test";
import {
  WEB_ALT_SCROLL_CHANNEL,
  WebBridgeManager,
  isEffectiveVimiumEnabled,
  isLocalHtmlUrl,
  parseNotificationConsoleLine,
  routeWebNavEvent,
  type WebNavUiActionKind,
} from "./web-bridges.main.js";
import { KomaId } from "../../platform/contract.js";

const komaA = KomaId("koma-a");
const komaB = KomaId("koma-b");
const web1 = KomaId("web-1");
const k1 = KomaId("k1");
const w1 = KomaId("w1");
const dt1 = KomaId("dt-1");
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
