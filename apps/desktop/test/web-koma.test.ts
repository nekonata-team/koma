import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { describe, it } from "node:test";
import {
  DevToolsKomaController,
  WebKomaManager,
  classifyLoadError,
  formatAcceptLanguage,
  isExternalAppUrl,
  isSupportedNavigationScheme,
  normalizeStartUrl,
  stripElectronUserAgent,
  type WebContentsLike,
  type WebKomaState,
  type WebViewInstanceLike,
  type WindowOpenDetailsLike,
  type WindowOpenResultLike,
} from "../src/features/web/web-koma-manager.main.js";

class FakeWebContents extends EventEmitter implements WebContentsLike {
  url = "about:blank";
  title = "";
  zoomFactor = 1.0;
  devToolsOpened = false;
  setDevToolsWebContents?: (devToolsWc: WebContentsLike) => void;
  inspectElement?: (x: number, y: number) => void;
  history: string[] = ["about:blank"];
  historyIndex = 0;
  reloadCount = 0;
  reloadIgnoreCacheCount = 0;
  stopCount = 0;
  lastLoadUrl: string | null = null;
  lastFind: { text: string; options?: unknown } | null = null;
  lastStopFindAction: string | null = null;
  private findSeq = 1;
  private windowOpenHandler:
    | ((details: WindowOpenDetailsLike) => WindowOpenResultLike<FakeWebContents>)
    | null = null;

  navigationHistory = {
    canGoBack: () => this.historyIndex > 0,
    canGoForward: () => this.historyIndex < this.history.length - 1,
    goBack: () => {
      if (this.historyIndex > 0) {
        this.historyIndex -= 1;
        const url = this.history[this.historyIndex];
        assert.ok(url !== undefined);
        this.navigateCommit(url);
      }
    },
    goForward: () => {
      if (this.historyIndex < this.history.length - 1) {
        this.historyIndex += 1;
        const url = this.history[this.historyIndex];
        assert.ok(url !== undefined);
        this.navigateCommit(url);
      }
    },
  };

  async loadURL(url: string): Promise<void> {
    this.lastLoadUrl = url;
    this.emit("did-start-loading");
    this.emit("did-start-navigation", {}, url, false, true);
    this.history = this.history.slice(0, this.historyIndex + 1);
    this.history.push(url);
    this.historyIndex = this.history.length - 1;
    this.navigateCommit(url);
    this.emit("did-finish-load");
    this.emit("did-stop-loading");
  }

  navigateCommit(url: string, title = ""): void {
    this.url = url;
    if (title) {
      this.title = title;
    }
    this.emit("did-navigate", {}, url);
    if (title) {
      this.emit("page-title-updated", {}, title);
    }
  }

  getURL(): string {
    return this.url;
  }

  getTitle(): string {
    return this.title;
  }

  reload(): void {
    this.reloadCount += 1;
  }

  reloadIgnoringCache(): void {
    this.reloadIgnoreCacheCount += 1;
  }

  stop(): void {
    this.stopCount += 1;
  }

  async setVisualZoomLevelLimits(): Promise<void> {}
  setZoomMode(): void {}

  setZoomFactor(factor: number): void {
    this.zoomFactor = factor;
  }

  getZoomFactor(): number {
    return this.zoomFactor;
  }

  findInPage(
    text: string,
    options?: { forward?: boolean; findNext?: boolean; matchCase?: boolean },
  ): number {
    this.lastFind = { text, options };
    const id = this.findSeq++;
    this.emit(
      "found-in-page",
      {},
      { requestId: id, activeMatchOrdinal: 1, matches: 3, finalUpdate: true },
    );
    return id;
  }

  stopFindInPage(action: "clearSelection" | "keepSelection" | "activateSelection"): void {
    this.lastStopFindAction = action;
  }

  openDevTools(): void {
    this.devToolsOpened = true;
    this.emit("devtools-opened");
  }

  closeDevTools(): void {
    this.devToolsOpened = false;
    this.emit("devtools-closed");
  }

  isDevToolsOpened(): boolean {
    return this.devToolsOpened;
  }

  close(): void {}

  setWindowOpenHandler(
    handler: (details: WindowOpenDetailsLike) => WindowOpenResultLike<FakeWebContents>,
  ): void {
    this.windowOpenHandler = handler;
  }

  triggerWindowOpen(details: WindowOpenDetailsLike): WindowOpenResultLike<FakeWebContents> {
    if (!this.windowOpenHandler) {
      return { action: "deny" };
    }
    return this.windowOpenHandler(details);
  }
}

function createFakeView(): { view: WebViewInstanceLike<FakeWebContents>; wc: FakeWebContents } {
  const wc = new FakeWebContents();
  const view: WebViewInstanceLike<FakeWebContents> = {
    webContents: wc,
    setBounds() {},
    setVisible() {},
  };
  return { view, wc };
}

void describe("WebKomaManager", () => {
  void it("normalizes empty start URLs to about:blank and ignores subframe navigations", async () => {
    assert.equal(normalizeStartUrl(""), "about:blank");
    assert.equal(normalizeStartUrl("   "), "about:blank");
    assert.equal(normalizeStartUrl(undefined), "about:blank");

    const committed: Array<{ komaId: string; url: string }> = [];
    const manager = new WebKomaManager<FakeWebContents>({
      onUrlCommitted: (komaId, url) => committed.push({ komaId, url }),
    });
    const { view, wc } = createFakeView();
    const initial = manager.registerView("web-1", view, { initialUrl: "" });
    assert.equal(initial.url, "about:blank");

    await manager.navigate("web-1", "http://127.0.0.1:8080/page");
    assert.equal(manager.getState("web-1")?.url, "http://127.0.0.1:8080/page");
    assert.equal(manager.getState("web-1")?.canGoBack, true);

    // Subframe navigation must NOT overwrite parent URL.
    wc.emit("did-start-navigation", {}, "http://127.0.0.1:8080/iframe", false, false);
    wc.emit("did-navigate-in-page", {}, "http://127.0.0.1:8080/iframe#hash", false);
    assert.equal(manager.getState("web-1")?.url, "http://127.0.0.1:8080/page");

    assert.equal(manager.goBack("web-1"), true);
    assert.equal(manager.getState("web-1")?.url, "about:blank");
    assert.deepEqual(committed, [
      { komaId: "web-1", url: "http://127.0.0.1:8080/page" },
      { komaId: "web-1", url: "about:blank" },
    ]);
  });

  void it("tracks connection-refused and TLS failures on main frame and retries failed URL on reload", () => {
    assert.equal(classifyLoadError(-102, "ERR_CONNECTION_REFUSED"), "connection-refused");
    assert.equal(classifyLoadError(-107, "ERR_SSL_PROTOCOL_ERROR"), "tls-handshake");
    assert.equal(classifyLoadError(-202, "ERR_CERT_AUTHORITY_INVALID"), "tls-handshake");

    const manager = new WebKomaManager<FakeWebContents>();
    const { view, wc } = createFakeView();
    manager.registerView("web-1", view);

    // Subframe failure should be ignored.
    wc.emit("did-fail-load", {}, -102, "ERR_CONNECTION_REFUSED", "http://127.0.0.1:1/sub", false);
    assert.equal(manager.getState("web-1")?.lastError, null);

    // Main-frame failure should record failed URL and kind.
    wc.emit("did-fail-load", {}, -107, "ERR_SSL_PROTOCOL_ERROR", "https://127.0.0.1:8443/", true);
    const failedState = manager.getState("web-1");
    assert.equal(failedState?.lastError?.kind, "tls-handshake");
    assert.equal(failedState?.lastError?.validatedURL, "https://127.0.0.1:8443/");
    assert.equal(failedState?.url, "https://127.0.0.1:8443/");

    // Reload retries the failed URL via loadURL instead of reloading chrome-error://.
    manager.reload("web-1");
    assert.equal(wc.lastLoadUrl, "https://127.0.0.1:8443/");
  });

  void it("preserves foreground/background disposition, opener, and rejects unsupported schemes without GET", () => {
    assert.equal(isSupportedNavigationScheme("https://example.com"), true);
    assert.equal(isSupportedNavigationScheme("about:blank"), true);
    assert.equal(isSupportedNavigationScheme("mailto:test@example.com"), false);
    assert.equal(isSupportedNavigationScheme("custom-app://open"), false);

    const children: Array<{ komaId: string; openerKomaId: string; foreground: boolean }> = [];
    const external: Array<{ komaId: string; url: string }> = [];
    const manager = new WebKomaManager<FakeWebContents>({
      createChildView: (openerKomaId, url, foreground) => {
        assert.equal(openerKomaId, "web-1");
        assert.equal(url, "http://127.0.0.1:8080/next");
        assert.equal(foreground, false);
        return { komaId: "koma-2", view: createFakeView().view };
      },
      onChildWindowCreated: (ev) =>
        children.push({
          komaId: ev.komaId,
          openerKomaId: ev.openerKomaId,
          foreground: ev.foreground,
        }),
      onExternalUrl: (komaId, url) => external.push({ komaId, url }),
    });
    const { view, wc } = createFakeView();
    manager.registerView("web-1", view);

    // Unsupported scheme is denied and not converted to loadURL.
    const denied = wc.triggerWindowOpen({
      url: "mailto:user@example.com",
      frameName: "_blank",
      features: "",
      disposition: "new-window",
    });
    assert.equal(denied.action, "deny");
    assert.deepEqual(external, [{ komaId: "web-1", url: "mailto:user@example.com" }]);

    wc.navigateCommit("https://example.test/");
    for (const url of [
      "file:///tmp/local.html",
      "file:///tmp/manual.pdf",
      "view-source:file:///tmp/local.txt",
    ]) {
      assert.equal(
        wc.triggerWindowOpen({ url, frameName: "", features: "", disposition: "new-window" })
          .action,
        "deny",
      );
      let blocked = false;
      wc.emit(
        "will-navigate",
        {
          preventDefault: () => {
            blocked = true;
          },
        },
        url,
      );
      assert.ok(blocked);
    }
    // Middle-click -> background-tab preserves foreground=false.
    const bg = wc.triggerWindowOpen({
      url: "http://127.0.0.1:8080/next",
      frameName: "",
      features: "",
      disposition: "background-tab",
    });
    assert.equal(bg.action, "allow");
    assert.equal(
      typeof bg.action === "string" && bg.action === "allow" && typeof bg.createWindow,
      "function",
    );
    if (bg.action === "allow" && bg.createWindow) {
      bg.createWindow({});
    }
    assert.deepEqual(children, [{ komaId: "koma-2", openerKomaId: "web-1", foreground: false }]);
    assert.equal(manager.getState("koma-2")?.openerKomaId, "web-1");
  });

  void it("routes approved app callbacks from top-level redirects only", () => {
    const external: string[] = [];
    const manager = new WebKomaManager<FakeWebContents>({
      onExternalUrl: (_, url) => external.push(url),
    });
    const { view, wc } = createFakeView();
    manager.registerView("web-1", view);
    const url = "slack://open?team=test";
    for (const isMainFrame of [false, true]) {
      let cancelled = false;
      wc.emit("will-redirect", {
        url,
        isMainFrame,
        preventDefault: () => {
          cancelled = true;
        },
      });
      assert.equal(cancelled, isMainFrame);
    }
    assert.deepEqual(external, [url]);
    assert.ok(isExternalAppUrl("vscode://extension/callback"));
    assert.ok(isExternalAppUrl("obsidian://open?vault=notes"));
    assert.ok(isExternalAppUrl("notion://www.notion.so/page"));
    assert.ok(!isExternalAppUrl("http://example.com"));
    assert.ok(!isExternalAppUrl("https://example.com"));
    assert.ok(!isExternalAppUrl("file:///etc/passwd"));
    assert.ok(!isExternalAppUrl("javascript:alert(1)"));
    assert.ok(!isExternalAppUrl("data:text/html,hi"));
    assert.ok(!isExternalAppUrl("blob:https://example.com/123"));
    assert.ok(!isExternalAppUrl("devtools://devtools/bundled/inspector.html"));
    assert.ok(!isExternalAppUrl("chrome://settings"));
    assert.ok(!isExternalAppUrl("obsidian://open with space"));
  });

  void it("maintains independent zoom per KomaId across navigations and supports find/devtools", async () => {
    const states: WebKomaState[] = [];
    const manager = new WebKomaManager<FakeWebContents>({
      onStateChange: (s) => states.push(s),
    });
    const a = createFakeView();
    const b = createFakeView();
    manager.registerView("web-a", a.view, { initialUrl: "http://127.0.0.1:8080/one" });
    manager.registerView("web-b", b.view, { initialUrl: "http://127.0.0.1:8080/two" });

    manager.setZoomFactor("web-a", 1.5);
    manager.setZoomFactor("web-b", 0.75);
    assert.equal(a.wc.getZoomFactor(), 1.5);
    assert.equal(b.wc.getZoomFactor(), 0.75);

    // Simulate Chromium resetting zoom on navigation; manager must re-apply per-Koma zoom.
    a.wc.zoomFactor = 1.0;
    await manager.navigate("web-a", "http://127.0.0.1:8080/other");
    assert.equal(a.wc.getZoomFactor(), 1.5);
    assert.equal(b.wc.getZoomFactor(), 0.75);

    manager.findInPage("web-a", "hello");
    assert.equal(manager.getState("web-a")?.findState?.matches, 3);
    manager.stopFindInPage("web-a");
    assert.equal(manager.getState("web-a")?.findState, null);

    assert.equal(manager.toggleDevTools("web-a"), true);
    assert.equal(manager.getState("web-a")?.devToolsOpen, true);
    assert.equal(manager.toggleDevTools("web-a"), false);
    assert.equal(manager.getState("web-a")?.devToolsOpen, false);
    assert.ok(states.length > 0);
  });

  void it("allows explicit local files, keeps committed URL on abort, and formats Accept-Language", async () => {
    assert.equal(isSupportedNavigationScheme("file:///tmp/index.html"), true);
    assert.equal(isSupportedNavigationScheme("file:///tmp/index.HTM?tab=1"), true);
    assert.equal(isSupportedNavigationScheme("file:///tmp/manual.pdf"), true);
    assert.equal(isSupportedNavigationScheme("file://remote/share/index.html"), false);
    assert.equal(isSupportedNavigationScheme("javascript:alert(1)"), false);

    assert.equal(
      formatAcceptLanguage(["ja-JP", "en-JP", "ja"]),
      "ja-JP, ja;q=0.9, en-JP;q=0.8, en;q=0.7",
    );
    assert.equal(formatAcceptLanguage([]), "");

    const manager = new WebKomaManager<FakeWebContents>();
    const { view, wc } = createFakeView();
    manager.registerView("web-1", view, { initialUrl: "https://example.com/start" });
    wc.navigateCommit("https://example.com/start");

    // Aborted navigation (ERR_ABORTED = -3) must not replace the committed URL.
    wc.emit("did-start-navigation", {}, "https://example.com/download", false, true);
    wc.emit("did-redirect-navigation", {}, "https://example.com/redirect", false, true);
    wc.emit("did-fail-load", {}, -3, "ERR_ABORTED", "https://example.com/redirect", true);
    assert.equal(manager.getState("web-1")?.url, "https://example.com/start");
    assert.equal(manager.getState("web-1")?.lastError, null);
  });

  void it("opens, reuses, toggles, and cleans up DevTools as a dedicated Web Koma", () => {
    const events: string[] = [];
    const views = new Map<string, FakeWebContents>();
    const target = createFakeView();
    target.wc.url = "https://example.com/app";
    target.wc.title = "App";
    target.wc.setDevToolsWebContents = (devToolsWc) => {
      events.push(`attach:${devToolsWc === views.get("dt-1") ? "dt-1" : "other"}`);
    };
    const origOpen = target.wc.openDevTools.bind(target.wc);
    target.wc.openDevTools = () => {
      events.push("openDevTools");
      origOpen();
    };
    const origClose = target.wc.closeDevTools.bind(target.wc);
    target.wc.closeDevTools = () => {
      events.push("closeDevTools");
      origClose();
    };
    target.wc.inspectElement = (x, y) => {
      events.push(`inspect:${String(x)},${String(y)}`);
    };
    views.set("web-1", target.wc);

    let seq = 0;
    const ctrl = new DevToolsKomaController({
      getWebContents: (id) => views.get(id),
      getTargetLabel: () => "App",
      createDevToolsKoma: (targetId, label) => {
        const id = `dt-${String(++seq)}`;
        events.push(`create:${targetId}:${id}:${label}`);
        return id;
      },
      ensureView: (id) => {
        views.set(id, createFakeView().wc);
        events.push(`ensure:${id}`);
      },
      markDevToolsView: (id) => {
        events.push(`mark:${id}`);
      },
      focusKoma: (id) => {
        events.push(`focus:${id}`);
      },
      closeKoma: (id) => {
        views.delete(id);
        events.push(`close:${id}`);
      },
    });

    // Open with inspect point: setDevToolsWebContents must run before openDevTools/inspectElement.
    assert.equal(ctrl.open("web-1", { x: 12.6, y: 34.2 }), "dt-1");
    assert.deepEqual(events, [
      "create:web-1:dt-1:DevTools: App",
      "ensure:dt-1",
      "mark:dt-1",
      "attach:dt-1",
      "openDevTools",
      "inspect:13,34",
    ]);
    assert.equal(ctrl.isDevToolsKoma("dt-1"), true);

    // Re-inspect reuses existing DevTools Koma without creating a duplicate.
    events.length = 0;
    assert.equal(ctrl.open("web-1", { x: 5, y: 6 }), "dt-1");
    assert.deepEqual(events, ["focus:dt-1", "inspect:5,6"]);

    // Toggle closes DevTools Koma and target DevTools session.
    events.length = 0;
    assert.equal(ctrl.toggle("web-1"), false);
    assert.deepEqual(events, ["closeDevTools", "close:dt-1"]);
    assert.equal(ctrl.getDevToolsKomaId("web-1"), undefined);

    // Closing the DevTools Koma directly calls closeDevTools on target.
    assert.equal(ctrl.open("web-1"), "dt-2");
    events.length = 0;
    views.delete("dt-2");
    ctrl.handleViewClosed("dt-2");
    assert.deepEqual(events, ["closeDevTools"]);
    assert.equal(ctrl.getDevToolsKomaId("web-1"), undefined);

    // Mark DevTools view suppresses onUrlCommitted and external URL forwarding for devtools:.
    const committed: string[] = [];
    const external: string[] = [];
    const manager = new WebKomaManager<FakeWebContents>({
      onUrlCommitted: (_id, url) => committed.push(url),
      onExternalUrl: (_id, url) => external.push(url),
    });
    const dt = createFakeView();
    manager.registerView("dt-x", dt.view);
    manager.markDevToolsView("dt-x");
    const prevent = {
      count: 0,
      preventDefault() {
        this.count += 1;
      },
    };
    dt.wc.emit("will-navigate", prevent, "devtools://devtools/bundled/devtools_app.html");
    dt.wc.navigateCommit("devtools://devtools/bundled/devtools_app.html");
    assert.equal(prevent.count, 0);
    assert.deepEqual(external, []);
    assert.deepEqual(committed, []);
  });

  void it("strips app and Electron tokens from the browser User-Agent", () => {
    const expected =
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0.0.0 Safari/537.36";
    assert.equal(
      stripElectronUserAgent(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Koma/0.1.0 Chrome/146.0.0.0 Electron/45.7.0 Safari/537.36",
      ),
      expected,
    );
    assert.equal(
      stripElectronUserAgent(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) @koma/desktop/0.0.0 Chrome/146.0.0.0 Electron/45.7.0-beta.1 Safari/537.36",
      ),
      expected,
    );
    assert.equal(stripElectronUserAgent(expected), expected);
  });
});
