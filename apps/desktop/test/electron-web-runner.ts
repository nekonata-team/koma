import {
  saveSessionCookies,
  restoreSessionCookies,
} from "../src/features/web/session-cookies.main.js";
import { waitUntil } from "./wait-until.js";
import assert from "node:assert/strict";
import { app, BrowserWindow, WebContentsView, session, safeStorage } from "electron";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer as createNetServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { WebKomaManager } from "../src/features/web/web-koma-manager.main.js";
import { WEB_CONTENT_PREFERENCES } from "../src/shared/contract.js";

const tempUserData = mkdtempSync(join(tmpdir(), "koma-web-e2e-"));
app.setPath("userData", tempUserData);
app.dock?.hide();

function readBody(req: IncomingMessage): Promise<string> {
  return new Promise((resolve) => {
    const chunks: Buffer[] = [];
    req.on("data", (c: Buffer) => chunks.push(c));
    req.on("end", () => resolve(Buffer.concat(chunks).toString("utf8")));
  });
}

function listeningPort(server: { address(): { port: number } | string | null }): number {
  const address = server.address();
  assert.ok(address && typeof address !== "string");
  return address.port;
}

async function run(): Promise<void> {
  let step = "init";
  try {
    const receivedPosts: string[] = [];

    const server = createServer(async (req: IncomingMessage, res: ServerResponse) => {
      const url = req.url ?? "/";
      if (req.method === "POST" && url === "/post-echo") {
        const body = await readBody(req);
        receivedPosts.push(body);
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          `<!doctype html><html><title>POST Echo</title><body><div id="echo">${body}</div></body></html>`,
        );
        return;
      }
      if (url === "/page1") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          "<!doctype html><html><title>Page One</title><body><p>find-me target find-me</p></body></html>",
        );
        return;
      }
      if (url === "/parent-with-iframe") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          '<!doctype html><html><title>Parent</title><body><iframe id="sub" src="/frame1"></iframe></body></html>',
        );
        return;
      }
      if (url === "/frame1") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end("<!doctype html><html><body>Frame 1</body></html>");
        return;
      }
      if (url === "/frame2") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end("<!doctype html><html><body>Frame 2</body></html>");
        return;
      }
      if (url === "/post-form") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          "<!doctype html><html><title>Form</title><body>" +
            '<form id="f" method="POST" target="_blank" action="/post-echo">' +
            '<input name="payload" value="koma-post-body" />' +
            '<button id="btn" type="submit">Submit</button>' +
            "</form></body></html>",
        );
        return;
      }
      if (url === "/blank-opener") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end("<!doctype html><html><title>Opener</title><body>Opener</body></html>");
        return;
      }
      if (url === "/target") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          '<!doctype html><html><title>Target</title><body><div id="opener"></div>' +
            "<script>document.getElementById('opener').textContent = window.opener ? 'has-opener' : 'no-opener';</script>" +
            "</body></html>",
        );
        return;
      }
      if (url === "/middle-link") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          '<!doctype html><html><title>Middle</title><body style="margin:0">' +
            '<a id="lnk" href="/target" style="display:block;width:200px;height:60px;">Open</a>' +
            "</body></html>",
        );
        return;
      }
      if (url === "/zoom-a" || url === "/zoom-b" || url === "/zoom-a-2") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><html><title>${url}</title><body>${url}</body></html>`);
        return;
      }
      res.writeHead(200, { "content-type": "text/plain" });
      res.end("ok");
    });

    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    const address = server.address();
    if (!address || typeof address === "string") {
      throw new Error("Expected numeric port");
    }
    const port = address.port;
    const baseUrl = `http://127.0.0.1:${port}`;

    // Second server on localhost for cross-origin OOPIF iframe test.
    const oopifServer = createServer((req, res) => {
      if (req.url === "/oopif-child") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          '<!doctype html><html><body style="margin:0"><input id="inp" style="width:200px;height:40px" autofocus type="text" /></body></html>',
        );
        return;
      }
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      res.end("ok");
    });
    await new Promise<void>((resolve) => oopifServer.listen(0, "127.0.0.1", resolve));
    const oopifPort = listeningPort(oopifServer);

    // Parent server serving OOPIF parent page.
    const parentServer = createServer((req, res) => {
      if (req.url === "/oopif-parent") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          `<!doctype html><html><title>OOPIF Parent</title><body style="margin:0"><iframe id="f" src="http://localhost:${oopifPort}/oopif-child" style="width:300px;height:100px;border:0"></iframe></body></html>`,
        );
        return;
      }
      res.writeHead(404);
      res.end();
    });
    await new Promise<void>((resolve) => parentServer.listen(0, "127.0.0.1", resolve));
    const parentOopifPort = listeningPort(parentServer);

    // Closed port for connection-refused + retry test.
    const probe = createNetServer();
    await new Promise<void>((resolve) => probe.listen(0, "127.0.0.1", resolve));
    const closedPort = listeningPort(probe);
    await new Promise<void>((resolve) => probe.close(() => resolve()));

    // Invalid TLS server that sends plain HTTP bytes on a TLS port to trigger SSL handshake failure.
    const badTlsServer = createNetServer((socket) => {
      socket.once("data", () => {
        socket.write("HTTP/1.1 400 Bad Request\r\n\r\n");
        socket.end();
      });
    });
    await new Promise<void>((resolve) => badTlsServer.listen(0, "127.0.0.1", resolve));
    const badTlsPort = listeningPort(badTlsServer);

    const profile = session.fromPartition("persist:login");
    const url = "https://login.example.test/";
    await profile.cookies.set({
      url,
      name: "__Host-login",
      value: "test",
      secure: true,
      httpOnly: true,
      path: "/",
      sameSite: "strict",
    });
    await saveSessionCookies(profile);
    await profile.cookies.remove(url, "__Host-login");
    await restoreSessionCookies(profile);
    if (
      (await safeStorage.isAsyncEncryptionAvailable()) &&
      (process.platform !== "linux" || safeStorage.getSelectedStorageBackend() !== "basic_text")
    ) {
      const [login] = await profile.cookies.get({ url });
      assert.ok(login?.session && login.hostOnly && login.httpOnly && login.secure);
      assert.equal(login.sameSite, "strict");
      await profile.cookies.remove(url, "__Host-login");
      await restoreSessionCookies(profile);
      assert.deepEqual(await profile.cookies.get({ url }), []);
    }
    const partition = "koma-web-e2e-test";
    const browsing = session.fromPartition(partition);
    await browsing.cookies.set({ url, name: "private", value: "private" });
    await saveSessionCookies(browsing);
    await browsing.cookies.remove(url, "private");
    await restoreSessionCookies(browsing);
    assert.deepEqual(await browsing.cookies.get({ url }), []);
    const win = new BrowserWindow({ width: 800, height: 600, show: false });

    const childViews = new Map<string, WebContentsView>();
    const childEvents: Array<{
      komaId: string;
      openerKomaId: string;
      foreground: boolean;
      url: string;
    }> = [];

    const createIsolated = (
      createOptions?: Electron.WebContentsViewConstructorOptions,
    ): WebContentsView => {
      const view = new WebContentsView({
        ...(createOptions?.webContents ? { webContents: createOptions.webContents } : {}),
        webPreferences: {
          ...createOptions?.webPreferences,
          ...WEB_CONTENT_PREFERENCES,
          session: browsing,
        },
      });
      win.contentView.addChildView(view);
      view.setBounds({ x: 0, y: 0, width: 600, height: 400 });
      return view;
    };

    const manager = new WebKomaManager({
      createChildView: (openerKomaId, _url, _foreground, createOptions) => {
        const komaId = `${openerKomaId}-child-${childViews.size + 1}`;
        const view = createIsolated(createOptions);
        childViews.set(komaId, view);
        return { komaId, view };
      },
      onChildWindowCreated: (ev) => {
        childEvents.push({
          komaId: ev.komaId,
          openerKomaId: ev.openerKomaId,
          foreground: ev.foreground,
          url: ev.url,
        });
      },
    });

    const view1 = createIsolated();
    manager.registerView("web-1", view1, { initialUrl: "" });
    assert.equal(manager.getState("web-1")?.url, "about:blank");

    // 1. Blank -> HTTP -> Back
    await manager.navigate("web-1", "about:blank");
    await manager.navigate("web-1", `${baseUrl}/page1`);
    await waitUntil(() => manager.getState("web-1")?.title === "Page One", 5000, "Page One title");
    assert.equal(manager.getState("web-1")?.url, `${baseUrl}/page1`);
    assert.equal(manager.getState("web-1")?.canGoBack, true);

    // Find in page + DevTools
    manager.findInPage("web-1", "find-me");
    await waitUntil(
      () => (manager.getState("web-1")?.findState?.matches ?? 0) === 2,
      5000,
      "findInPage matches === 2",
    );
    manager.stopFindInPage("web-1");
    assert.equal(manager.getState("web-1")?.findState, null);

    assert.equal(manager.toggleDevTools("web-1"), true);
    await waitUntil(
      () => manager.getState("web-1")?.devToolsOpen === true,
      5000,
      "devtools opened",
    );
    assert.equal(manager.toggleDevTools("web-1"), false);
    await waitUntil(
      () => manager.getState("web-1")?.devToolsOpen === false,
      5000,
      "devtools closed",
    );

    assert.equal(manager.goBack("web-1"), true);
    await waitUntil(
      () => manager.getState("web-1")?.url === "about:blank",
      5000,
      "goBack to about:blank",
    );

    // 2. Subframe navigation does NOT change parent URL
    await manager.navigate("web-1", `${baseUrl}/parent-with-iframe`);
    await waitUntil(() => manager.getState("web-1")?.title === "Parent", 5000, "Parent loaded");
    await view1.webContents.executeJavaScript(
      "document.getElementById('sub').contentWindow.location.href = '/frame2';",
    );
    await new Promise((r) => setTimeout(r, 200));
    assert.equal(manager.getState("web-1")?.url, `${baseUrl}/parent-with-iframe`);

    // 3. Connection refused -> retry after server starts on that port
    try {
      await manager.navigate("web-1", `http://127.0.0.1:${closedPort}/recovered`);
    } catch {
      // loadURL rejects on net error; did-fail-load records lastError.
    }
    await waitUntil(
      () => manager.getState("web-1")?.lastError?.kind === "connection-refused",
      5000,
      "connection-refused error",
    );
    const recoveryServer = createServer((_req, res) => {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      res.end("<!doctype html><html><title>Recovered</title><body>ok</body></html>");
    });
    await new Promise<void>((resolve) => recoveryServer.listen(closedPort, "127.0.0.1", resolve));
    manager.reload("web-1");
    await waitUntil(
      () => manager.getState("web-1")?.title === "Recovered",
      5000,
      "retry recovered",
    );
    await new Promise<void>((resolve) => recoveryServer.close(() => resolve()));

    // TLS handshake failure
    try {
      await manager.navigate("web-1", `https://127.0.0.1:${badTlsPort}/tls-fail`);
    } catch {
      // loadURL rejects on SSL error.
    }
    await waitUntil(
      () => manager.getState("web-1")?.lastError?.kind === "tls-handshake",
      5000,
      "tls-handshake error",
    );

    // 4. POST body preserved on target="_blank"
    await manager.navigate("web-1", `${baseUrl}/post-form`);
    await waitUntil(() => manager.getState("web-1")?.title === "Form", 5000, "Form loaded");
    await view1.webContents.executeJavaScript("document.getElementById('btn').click();");
    await waitUntil(() => receivedPosts.length === 1, 5000, "POST body received");
    assert.equal(receivedPosts[0], "payload=koma-post-body");
    const postChildId = childEvents.at(-1)?.komaId;
    assert.ok(postChildId);
    await waitUntil(
      () => manager.getState(postChildId)?.title === "POST Echo",
      5000,
      `POST Echo child title (state=${JSON.stringify(manager.getState(postChildId))}, wcTitle=${childViews.get(postChildId)?.webContents.getTitle()}, wcUrl=${childViews.get(postChildId)?.webContents.getURL()})`,
    );

    // 5. about:blank -> navigation + window.opener preserved
    await manager.navigate("web-1", `${baseUrl}/blank-opener`);
    await waitUntil(() => manager.getState("web-1")?.title === "Opener", 5000, "Opener loaded");
    const countBeforeBlank = childEvents.length;
    await view1.webContents.executeJavaScript(
      `const c = window.open('about:blank', '_blank'); setTimeout(() => { c.location.href = '${baseUrl}/target'; }, 50);`,
    );
    await waitUntil(() => childEvents.length > countBeforeBlank, 5000, "about:blank child created");
    const blankChildId = childEvents.at(-1)?.komaId;
    assert.ok(blankChildId);
    await waitUntil(
      () => manager.getState(blankChildId)?.title === "Target",
      5000,
      "about:blank navigated to /target",
    );
    const blankChild = childViews.get(blankChildId);
    assert.ok(blankChild);
    const openerText: unknown = await blankChild.webContents.executeJavaScript(
      "document.getElementById('opener').textContent",
    );
    assert.equal(openerText, "has-opener");

    // 6. Independent zoom on same origin across 2 komas + preserved across navigation
    const viewA = createIsolated();
    const viewB = createIsolated();
    manager.registerView("zoom-a", viewA);
    manager.registerView("zoom-b", viewB);
    await manager.navigate("zoom-a", `${baseUrl}/zoom-a`);
    await manager.navigate("zoom-b", `${baseUrl}/zoom-b`);
    const dprA: unknown = await viewA.webContents.executeJavaScript("devicePixelRatio");
    const dprB: unknown = await viewB.webContents.executeJavaScript("devicePixelRatio");
    assert.ok(typeof dprA === "number" && typeof dprB === "number");
    manager.setZoomFactor("zoom-a", 1.5);
    manager.setZoomFactor("zoom-b", 0.75);
    await waitUntil(() => dprMatches(viewA, dprA, 1.5), 5000, "zoom-a page zoom 1.5");
    await waitUntil(() => dprMatches(viewB, dprB, 0.75), 5000, "zoom-b page zoom 0.75");

    await manager.navigate("zoom-a", `${baseUrl}/zoom-a-2`);
    await waitUntil(
      () => manager.getState("zoom-a")?.title === "/zoom-a-2",
      5000,
      "zoom-a navigated",
    );
    await waitUntil(() => dprMatches(viewA, dprA, 1.5), 5000, "zoom-a preserved after navigation");
    assert.ok(await dprMatches(viewB, dprB, 0.75));

    step = "oopif";
    // 7. Cross-origin (OOPIF) DOM input
    const viewOopif = createIsolated();
    manager.registerView("oopif-1", viewOopif);
    await manager.navigate("oopif-1", `http://127.0.0.1:${parentOopifPort}/oopif-parent`);
    await waitUntil(
      () =>
        manager.getState("oopif-1")?.title === "OOPIF Parent" &&
        manager.getState("oopif-1")?.loading === false,
      5000,
      "OOPIF parent loaded",
    );
    await waitUntil(
      async () => {
        const frame = viewOopif.webContents.mainFrame.frames[0];
        if (!frame || !frame.url.includes("/oopif-child")) {
          return false;
        }
        try {
          return (
            (await frame.executeJavaScript("Boolean(document.getElementById('inp'))")) === true
          );
        } catch {
          return false;
        }
      },
      5000,
      "OOPIF input ready",
    );
    const childFrame = viewOopif.webContents.mainFrame.frames[0];
    assert.ok(childFrame);

    step = "oopif-insert";
    const activeOk = await childFrame.executeJavaScript(
      "(() => { const el = document.getElementById('inp'); el.focus(); el.setRangeText('oopif'); el.dispatchEvent(new Event('input', { bubbles: true })); return document.activeElement === el; })()",
    );
    assert.equal(activeOk, true);
    step = "oopif-verify";
    await waitUntil(
      async () => {
        const f = viewOopif.webContents.mainFrame.frames[0];
        if (!f) return false;
        try {
          return (await f.executeJavaScript("document.getElementById('inp').value")) === "oopif";
        } catch {
          return false;
        }
      },
      5000,
      "OOPIF input typed",
    );
    assert.equal(
      manager.getState("oopif-1")?.url,
      `http://127.0.0.1:${parentOopifPort}/oopif-parent`,
    );

    win.close();
    server.close();
    oopifServer.close();
    parentServer.close();
    badTlsServer.close();
    rmSync(tempUserData, { recursive: true, force: true });
  } catch (err) {
    throw new Error(`Failed at step=${step}: ${err instanceof Error ? err.message : String(err)}`, {
      cause: err,
    });
  }
}

async function dprMatches(
  view: WebContentsView,
  initial: number,
  factor: number,
): Promise<boolean> {
  return (
    Math.abs((await view.webContents.executeJavaScript("devicePixelRatio")) - initial * factor) <
    0.01
  );
}

void app
  .whenReady()
  .then(run)
  .then(() => app.exit(0))
  .catch((err: unknown) => {
    console.error(err);
    rmSync(tempUserData, { recursive: true, force: true });
    app.exit(1);
  });
