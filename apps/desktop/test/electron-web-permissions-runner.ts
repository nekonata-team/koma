import { waitUntil } from "./wait-until.js";
import { isObjectRecord } from "../src/shared/record.js";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { app, BrowserWindow, WebContentsView, ipcMain, session } from "electron";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer as createNetServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { getNativeBridge } from "../src/platform/native.js";
import { WebKomaManager } from "../src/features/web/web-koma-manager.main.js";
import {
  type KomaApiEvent,
  WebBridgeManager,
  type WebNotification,
} from "../src/features/web/web-bridges.main.js";
import {
  type DownloadUpdateEvent,
  WebPermissionManager,
} from "../src/features/web/web-permissions.main.js";
import { createIsolatedWebView } from "../src/platform/window.js";
import { KomaId, WEB_CONTENT_PREFERENCES } from "../src/shared/contract.js";

const komaA = KomaId("koma-a");
const komaB = KomaId("koma-b");
const komaPriv = KomaId("koma-priv");

const tempRoot = mkdtempSync(join(tmpdir(), "koma-web-perm-"));
app.setPath("userData", join(tempRoot, "userData"));
app.dock?.hide();

// This tests trusted key delivery, not just whether the bridge was installed.
async function checkVimiumKeys(
  win: BrowserWindow,
  viewA: WebContentsView,
  bridgeA: WebBridgeManager,
  url: string,
): Promise<void> {
  await viewA.webContents.loadURL(url);
  await waitUntil(
    async () =>
      (await viewA.webContents.executeJavaScript(`Boolean(window.__komaWebNavigation)`)) === true,
    5000,
    "Vimium injected on ignored host",
  );
  const dispatchTrustedKey = async (key: string): Promise<void> => {
    win.show();
    win.focus();
    viewA.webContents.focus();
    await waitUntil(
      () => viewA.webContents.executeJavaScript("document.hasFocus()"),
      2000,
      "Vimium page focused",
    );
    viewA.webContents.debugger.attach("1.3");
    try {
      const vk = key.toUpperCase().charCodeAt(0);
      const code = `Key${key.toUpperCase()}`;
      await viewA.webContents.debugger.sendCommand("Input.dispatchKeyEvent", {
        type: "keyDown",
        key,
        code,
        windowsVirtualKeyCode: vk,
        text: key,
        unmodifiedText: key,
      });
      await viewA.webContents.debugger.sendCommand("Input.dispatchKeyEvent", {
        type: "keyUp",
        key,
        code,
        windowsVirtualKeyCode: vk,
      });
    } finally {
      viewA.webContents.debugger.detach();
    }
  };

  // On ignored host (127.0.0.1), pressing 'f' must NOT open hints while inherit
  await dispatchTrustedKey("f");
  await new Promise((r) => setTimeout(r, 80));
  const hintsWhenIgnored: unknown = await viewA.webContents.executeJavaScript(
    `document.querySelectorAll('[data-koma-web-hints]').length`,
  );
  assert.equal(hintsWhenIgnored, 0);

  // Override enabled -> 'f' opens hint overlay
  bridgeA.setVimiumOverride(komaA, "enabled");
  await new Promise((r) => setTimeout(r, 100));
  await viewA.webContents.executeJavaScript(
    `window.__diagKeys = []; document.addEventListener('keydown', (e) => window.__diagKeys.push(e.key + ':' + e.isTrusted), true);`,
  );
  await dispatchTrustedKey("f");
  await waitUntil(
    async () =>
      (await viewA.webContents.executeJavaScript(
        `document.querySelectorAll('[data-koma-web-hints]').length > 0`,
      )) === true,
    2000,
    "Vimium hints after override enabled",
  ).catch(async (err) => {
    const diag: unknown = await viewA.webContents.executeJavaScript(
      `JSON.stringify({ keys: window.__diagKeys, hints: document.querySelectorAll('[data-koma-web-hints]').length, linkRect: document.getElementById('lnk')?.getBoundingClientRect() })`,
    );
    throw new Error(`${String(err)} | diag=${String(diag)}`);
  });
}

async function run(): Promise<void> {
  let step = "init";
  try {
    const stateDirA = join(tempRoot, "state-a");
    const stateDirB = join(tempRoot, "state-b");
    const privateStateDir = join(tempRoot, "state-private");
    const downloadPath = join(tempRoot, "report.txt");
    const uploadFilePath = join(tempRoot, "upload.txt");
    writeFileSync(uploadFilePath, "koma-upload-payload", "utf8");

    const permittedHtmlPath = join(
      tempRoot,
      process.platform === "win32" ? "資料 #1%.html" : "資料 #1?%.html",
    );
    const otherHtmlPath = join(tempRoot, "other.html");
    const unpermittedHtmlPath = join(tempRoot, "unpermitted.html");
    const subframeHtmlPath = join(tempRoot, "subframe.html");

    writeFileSync(
      subframeHtmlPath,
      `<!doctype html><title>Subframe</title>
<script>
window.__subframeHasKoma = typeof window.koma !== 'undefined';
</script>`,
      "utf8",
    );
    writeFileSync(
      permittedHtmlPath,
      `<!doctype html><title>Permitted API</title>
<iframe id="sub" src="${pathToFileURL(subframeHtmlPath).toString()}"></iframe>`,
      "utf8",
    );
    writeFileSync(otherHtmlPath, `<!doctype html><title>Other Local</title><p>other</p>`, "utf8");
    writeFileSync(
      unpermittedHtmlPath,
      `<!doctype html><title>Unpermitted Local</title><p>unpermitted</p>`,
      "utf8",
    );

    const testAuthUser = "koma";
    const testAuthCred = randomBytes(8).toString("hex");
    const server = createServer((req: IncomingMessage, res: ServerResponse) => {
      const url = req.url ?? "/";
      if (url === "/notify") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><head><script>
window.__earlyNavigation = !!window.__komaWebNavigation;
window.__headNotifName = globalThis.Notification?.name ?? "";
new Notification("Head Early", { body: "From head" });
</script></head><title>Notify Page</title>
<iframe id="sub" src="/notify-sub"></iframe>`);
      } else if (url === "/notify-sub") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><title>Notify Sub</title>`);
      } else if (url === "/auth") {
        const auth = req.headers.authorization;
        const expected = `Basic ${Buffer.from(`${testAuthUser}:${testAuthCred}`).toString("base64")}`;
        if (auth !== expected) {
          res.writeHead(401, {
            "WWW-Authenticate": 'Basic realm="KomaTest"',
            "content-type": "text/plain",
          });
          res.end("Unauthorized");
          return;
        }
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><title>Auth OK</title><p id="status">auth-ok</p>`);
      } else if (url === "/download") {
        res.writeHead(200, {
          "content-type": "text/plain; charset=utf-8",
          "content-disposition": 'attachment; filename="report.txt"',
        });
        res.end("koma-download-payload");
      } else if (url === "/controls") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><title>Controls</title>
<input id="fileInput" type="file" />
<select id="picker">
  <option value="alpha">Alpha</option>
  <option value="beta">Beta</option>
</select>
<div id="drag" draggable="true">Drag</div>
<div id="drop">Drop</div>
<a id="ext" href="mailto:user@example.test">Mail</a>
<video id="vid" muted playsinline></video>
<script>
window.__dropped = "";
document.getElementById("drag").addEventListener("dragstart", (e) => {
  e.dataTransfer.setData("text/plain", "koma-dnd-item");
});
document.getElementById("drop").addEventListener("dragover", (e) => e.preventDefault());
document.getElementById("drop").addEventListener("drop", (e) => {
  e.preventDefault();
  window.__dropped = e.dataTransfer.getData("text/plain");
});
</script>`);
      } else if (url === "/beforeunload") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><title>Leave Guard</title>
<script>
window.addEventListener("beforeunload", (e) => {
  e.preventDefault();
  e.returnValue = "";
});
</script>`);
      } else if (url === "/vimium") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(`<!doctype html><title>Vimium Page</title>
<a id="lnk" href="/controls">Go Controls</a>`);
      } else {
        res.writeHead(404);
        res.end("not found");
      }
    });

    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    const addr = server.address();
    if (!addr || typeof addr === "string") {
      throw new Error("Failed to bind HTTP server");
    }
    const baseUrl = `http://127.0.0.1:${addr.port}`;
    const localhostBaseUrl = `http://localhost:${addr.port}`;

    // Raw TCP server that sends garbage on TLS ClientHello to trigger SSL failure.
    const tlsFailServer = createNetServer((socket) => {
      socket.once("data", () => {
        socket.write("NOT_TLS_HANDSHAKE\r\n");
        socket.end();
      });
    });
    await new Promise<void>((resolve) => tlsFailServer.listen(0, "127.0.0.1", resolve));
    const tlsAddr = tlsFailServer.address();
    if (!tlsAddr || typeof tlsAddr === "string") {
      throw new Error("Failed to bind TLS fail server");
    }

    await app.whenReady();

    const win = new BrowserWindow({
      show: false,
      width: 1000,
      height: 700,
      webPreferences: { ...WEB_CONTENT_PREFERENCES },
    });

    const downloadUpdates: DownloadUpdateEvent[] = [];
    const notificationsA: WebNotification[] = [];
    const notificationsB: WebNotification[] = [];
    const apiEvents: KomaApiEvent[] = [];
    const externalUrls: string[] = [];

    const permA = new WebPermissionManager({
      stateDir: stateDirA,
      isPrivate: false,
      onPrompt: () => true,
      onDownloadUpdate: (ev) => downloadUpdates.push(ev),
      onAuthRequest: () => ({ username: testAuthUser, password: testAuthCred }),
      onBeforeUnload: () => true,
    });
    const permB = new WebPermissionManager({
      stateDir: stateDirB,
      isPrivate: false,
      onPrompt: () => false,
    });
    const permPriv = new WebPermissionManager({
      stateDir: privateStateDir,
      isPrivate: true,
      onPrompt: () => false,
    });

    const sesA = session.fromPartition("persist:web-perm-prof-a");
    const sesB = session.fromPartition("persist:web-perm-prof-b");
    const sesPriv = session.fromPartition("web-perm-private");
    permA.attachToSession(sesA);
    permB.attachToSession(sesB);
    permPriv.attachToSession(sesPriv);

    const bridgeA = new WebBridgeManager({
      profileKey: "prof-a",
      vimium: {
        enabled: true,
        ignoredHosts: ["127.0.0.1"],
        hintCharacters: "sadfjklewcmpgh",
      },
      onNotification: (n) => notificationsA.push(n),
      onKomaApi: (ev) => apiEvents.push(ev),
    });
    const bridgeB = new WebBridgeManager({
      profileKey: "prof-b",
      onNotification: (n) => notificationsB.push(n),
    });
    bridgeA.attachDocumentStart(sesA, ipcMain);
    bridgeB.attachDocumentStart(sesB, ipcMain);

    const webManager = new WebKomaManager({
      onExternalUrl: (_id, url) => externalUrls.push(url),
    });

    const createView = (
      komaId: KomaId,
      partition: string,
      perm: WebPermissionManager,
      bridge?: WebBridgeManager,
    ): WebContentsView => {
      const view = createIsolatedWebView(partition);
      win.contentView.addChildView(view);
      view.setBounds({ x: 0, y: 0, width: 800, height: 600 });
      webManager.registerView(komaId, view);
      perm.attachToWebContents(view.webContents, komaId);
      bridge?.attachToWebContents(view.webContents, komaId, "about:blank");
      return view;
    };

    const viewA = createView(komaA, "persist:web-perm-prof-a", permA, bridgeA);
    const viewB = createView(komaB, "persist:web-perm-prof-b", permB, bridgeB);
    const viewPriv = createView(komaPriv, "web-perm-private", permPriv);
    const close = () => {
      viewA.webContents.close();
      viewB.webContents.close();
      viewPriv.webContents.close();
      win.close();
      server.close();
      tlsFailServer.close();
      app.exit(0);
    };
    if (process.argv.includes("--foreground-vimium")) {
      step = "vimium-foreground";
      viewB.setVisible(false);
      viewPriv.setVisible(false);
      await checkVimiumKeys(win, viewA, bridgeA, `${baseUrl}/vimium`);
      close();
      return;
    }

    // 1. Profile/Private permission isolation
    step = "permission-isolation";
    assert.equal(await permA.requestPermission(baseUrl, "geolocation"), true);
    assert.equal(permA.getStoredPermission(baseUrl, "geolocation"), true);
    assert.equal(permB.getStoredPermission(baseUrl, "geolocation"), null);
    assert.equal(permPriv.getStoredPermission(baseUrl, "geolocation"), null);
    assert.equal(existsSync(join(privateStateDir, "site_permissions.json")), false);

    // Creating another Web Koma must preserve the Chromium handler for the shared Session.
    step = "geolocation-after-view-creation";
    const anotherA = createView(KomaId("koma-a2"), "persist:web-perm-prof-a", permA);
    await anotherA.webContents.loadURL(`${baseUrl}/notify`);
    assert.equal(
      await anotherA.webContents.executeJavaScript(
        'navigator.permissions.query({name: "geolocation"}).then(permission => permission.state)',
      ),
      "granted",
    );
    assert.equal(
      await anotherA.webContents.executeJavaScript(
        'navigator.permissions.query({name: "loopback-network"}).then(permission => permission.state)',
      ),
      "granted",
    );
    // Explicitly denied loopback permission must be reported as denied to Chromium.
    assert.equal(await permB.requestPermission(baseUrl, "loopback-network"), false);
    await viewB.webContents.loadURL(`${baseUrl}/notify-sub`);
    assert.equal(
      await viewB.webContents.executeJavaScript(
        'navigator.permissions.query({name: "loopback-network"}).then(permission => permission.state)',
      ),
      "denied",
    );
    anotherA.webContents.close();

    // 2. Profile-scoped Notifications + document-start head script + subframe rejection
    step = "notifications";
    await viewA.webContents.loadURL(`${baseUrl}/notify`);
    await viewB.webContents.loadURL(`${baseUrl}/notify`);
    assert.equal(await viewA.webContents.executeJavaScript("window.__earlyNavigation"), true);
    assert.equal(
      await viewA.webContents.executeJavaScript("window.__headNotifName"),
      "KomaNotification",
      "KomaNotification must be installed before <head> scripts run",
    );
    await waitUntil(
      () => notificationsA.length === 1 && notificationsB.length === 1,
      5000,
      "Document-start head notification delivery",
    );
    assert.equal(notificationsA[0]?.title, `127.0.0.1:${addr.port} — Head Early`);
    assert.equal(notificationsA[0]?.body, "From head");

    await viewA.webContents.executeJavaScript(
      `new Notification("Alert 1", { body: "Ready" }); true`,
    );
    await waitUntil(() => notificationsA.length === 2, 5000, "Profile A notification delivery");
    assert.equal(notificationsA[1]?.title, `127.0.0.1:${addr.port} — Alert 1`);
    assert.equal(notificationsB.length, 1);

    // Subframe notification attempt must not emit
    const frames = viewA.webContents.mainFrame.frames;
    if (frames.length > 0) {
      assert.ok(frames[0]);
      await frames[0].executeJavaScript(
        `console.info('__KOMA_WEB_NOTIFICATION__:forged:{"origin":"${baseUrl}","title":"Sub","body":"No"}')`,
      );
    }
    assert.equal(notificationsA.length, 2);

    // 3. Certificate/TLS error is NOT hidden
    step = "tls-error-not-hidden";
    await viewA.webContents.loadURL(`https://127.0.0.1:${tlsAddr.port}/`).catch(() => {});
    await waitUntil(
      () => webManager.getState(komaA)?.lastError?.kind === "tls-handshake",
      5000,
      "TLS error recorded without hiding",
    );

    // 4. HTTP Basic Auth (login)
    step = "http-auth";
    await viewA.webContents.loadURL(`${baseUrl}/auth`);
    const authText: unknown = await viewA.webContents.executeJavaScript(
      `document.getElementById("status")?.textContent ?? ""`,
    );
    assert.equal(authText, "auth-ok");

    // 5. Download (will-download)
    step = "download";
    sesA.once("will-download", (_event, item) => item.setSavePath(downloadPath));
    void viewA.webContents.loadURL(`${baseUrl}/download`).catch(() => {});
    await waitUntil(
      () => downloadUpdates.some((d) => d.state === "completed"),
      5000,
      "download completion",
    );
    assert.equal(readFileSync(downloadPath, "utf8"), "koma-download-payload");

    // 6. File upload (<input type="file">), <select>, DnD, <video>, external URL
    step = "controls-and-upload";
    await viewA.webContents.loadURL(`${baseUrl}/controls`);
    viewA.webContents.debugger.attach("1.3");
    const doc: unknown = await viewA.webContents.debugger.sendCommand("DOM.getDocument", {
      depth: -1,
    });
    assert.ok(
      isObjectRecord(doc) && isObjectRecord(doc.root) && typeof doc.root.nodeId === "number",
    );
    const node: unknown = await viewA.webContents.debugger.sendCommand("DOM.querySelector", {
      nodeId: doc.root.nodeId,
      selector: "#fileInput",
    });
    assert.ok(isObjectRecord(node) && typeof node.nodeId === "number");
    await viewA.webContents.debugger.sendCommand("DOM.setFileInputFiles", {
      nodeId: node.nodeId,
      files: [uploadFilePath],
    });
    viewA.webContents.debugger.detach();

    const uploadedContent: unknown = await viewA.webContents.executeJavaScript(
      `(async () => { const f = document.getElementById("fileInput").files[0]; return f ? f.name + ":" + (await f.text()) : ""; })()`,
    );
    assert.equal(uploadedContent, "upload.txt:koma-upload-payload");

    const selectedVal: unknown = await viewA.webContents.executeJavaScript(
      `(() => { const s = document.getElementById("picker"); s.value = "beta"; s.dispatchEvent(new Event("change")); return s.value; })()`,
    );
    assert.equal(selectedVal, "beta");

    const dndVal: unknown = await viewA.webContents.executeJavaScript(
      `(() => {
        const dt = new DataTransfer();
        const drag = document.getElementById("drag");
        const drop = document.getElementById("drop");
        drag.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer: dt }));
        drop.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt }));
        return window.__dropped;
      })()`,
    );
    assert.equal(dndVal, "koma-dnd-item");

    const pipSupported: unknown = await viewA.webContents.executeJavaScript(
      `typeof document.pictureInPictureEnabled === "boolean" && typeof document.getElementById("vid").requestPictureInPicture === "function"`,
    );
    assert.equal(pipSupported, true);

    await viewA.webContents.executeJavaScript(`document.getElementById("ext").click()`);
    await waitUntil(() => externalUrls.includes("mailto:user@example.test"), 3000, "external URL");

    // 7. BeforeUnload (will-prevent-unload)
    step = "beforeunload";
    await viewA.webContents.loadURL(`${baseUrl}/beforeunload`);
    await viewA.webContents.loadURL(`${baseUrl}/vimium`);
    assert.equal(viewA.webContents.getURL(), `${baseUrl}/vimium`);

    // 8. Both origins get the navigation bridge without a visible window.
    step = "vimium-injection";
    await waitUntil(
      () => viewA.webContents.executeJavaScript("Boolean(window.__komaWebNavigation)"),
      5000,
      "Vimium injected on ignored host",
    );

    // Localhost (not in ignoredHosts) works without override
    await viewA.webContents.loadURL(`${localhostBaseUrl}/vimium`);
    await waitUntil(
      async () =>
        (await viewA.webContents.executeJavaScript(`Boolean(window.__komaWebNavigation)`)) === true,
      5000,
      "Vimium on localhost",
    );

    // 9. Explicit-permission Koma API (allowed local HTML, subframe rejection, post-navigation revocation)
    step = "koma-api";
    const unpermittedUrl = pathToFileURL(unpermittedHtmlPath).toString();
    await viewA.webContents.loadURL(unpermittedUrl);
    assert.equal(
      await viewA.webContents.executeJavaScript(`typeof window.koma === "undefined"`),
      true,
    );

    const native = getNativeBridge();
    const resolve = (input: string) => native.resolveDesktopWebUrl(input, "brave");
    const textUrl = resolve(uploadFilePath);
    assert.equal(await webManager.navigate(komaA, textUrl), true);
    assert.equal(
      await viewA.webContents.executeJavaScript("document.body.innerText"),
      "koma-upload-payload",
    );
    assert.throws(() => bridgeA.enableKomaApi(komaA, textUrl));

    const permittedUrl = resolve(permittedHtmlPath);
    await webManager.navigate(komaA, permittedUrl);
    assert.equal(viewA.webContents.getTitle(), "Permitted API");
    assert.equal(await viewA.webContents.executeJavaScript("location.hash"), "");
    bridgeA.enableKomaApi(komaA, permittedUrl);
    await waitUntil(
      async () =>
        (await viewA.webContents.executeJavaScript(`typeof window.koma === "object"`)) === true,
      5000,
      "KomaAPI injected on permitted local HTML",
    );
    await viewA.webContents.executeJavaScript(
      `window.koma.komas.focus("koma-b"); window.koma.toast.show("Saved", { severity: "info" });`,
    );
    await waitUntil(() => apiEvents.length === 2, 5000, "KomaAPI events received");
    assert.deepEqual(apiEvents[0], {
      kind: "focus-koma",
      callerKomaId: "koma-a",
      targetKomaId: "koma-b",
    });
    assert.deepEqual(apiEvents[1], {
      kind: "show-toast",
      callerKomaId: "koma-a",
      message: "Saved",
      severity: "info",
    });

    // Subframe inside permitted local HTML must NOT have window.koma
    const subFrames = viewA.webContents.mainFrame.frames;
    assert.ok(subFrames.length > 0);
    assert.ok(subFrames[0]);
    const subframeHasKoma = await subFrames[0].executeJavaScript(
      `typeof window.koma !== "undefined"`,
    );
    assert.equal(subframeHasKoma, false);

    // Post-navigation revocation: navigating to other.html revokes Koma API
    const otherUrl = resolve(pathToFileURL(otherHtmlPath).href + "#section");
    await webManager.navigate(komaA, otherUrl);
    assert.equal(await viewA.webContents.executeJavaScript("location.hash"), "#section");
    assert.equal(bridgeA.isKomaApiPermitted(komaA, otherUrl, true), false);
    assert.equal(
      await viewA.webContents.executeJavaScript(`typeof window.koma === "undefined"`),
      true,
    );

    close();
  } catch (err) {
    console.error(`Web permissions Electron runner failed at step [${step}]:`, err);
    app.exit(1);
  } finally {
    try {
      rmSync(tempRoot, { recursive: true, force: true });
    } catch {
      // Ignore transient Chromium userData file locks on exit.
    }
  }
}

void run();
