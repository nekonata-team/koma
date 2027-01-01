import { dialog, shell, type BrowserWindow, type WebContents } from "electron";
import assert from "node:assert/strict";
import { createServer, type ServerResponse } from "node:http";
import { join } from "node:path";
import { mock } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { SHORT_TOAST_DURATION_MS } from "../../src/features/overlays/toast-timing.shared.js";
import { DESKTOP_IPC_CHANNEL } from "../../src/platform/contract.js";
import { waitUntil } from "../helpers/wait-until.js";

async function verifyNavigation(wc: WebContents, ui: WebContents, base: string) {
  let leave = false;
  let prompts = 0;
  const prompt = mock.method(
    dialog,
    "showMessageBoxSync",
    (_win: BrowserWindow, options: Electron.MessageBoxSyncOptions) => {
      assert.ok(options.buttons);
      assert.equal(options.defaultId, options.buttons.indexOf("Stay"));
      assert.equal(options.cancelId, options.defaultId);
      assert.equal(options.detail, base);
      prompts++;
      return options.buttons.indexOf(leave ? "Leave" : "Stay");
    },
  );
  const command = (op: string, target?: string) => () =>
    ui.executeJavaScript(`window.komaDesktop.executeCommand(${JSON.stringify({ op, target })})`);
  const history = wc.navigationHistory;
  const check = async (name: string, move: () => unknown, path: string) => {
    await wc.executeJavaScript(
      `
      document.querySelector('input').value = 'draft';
      window.onbeforeunload = event => event.preventDefault();
      true`,
      true,
    );
    const before = [wc.getURL(), history.getActiveIndex(), history.length()];
    prompts = 0;
    leave = false;
    await move();
    await waitUntil(() => prompts > 0 && !wc.isLoading(), 4000, `${name}: Stay`);
    assert.deepEqual([wc.getURL(), history.getActiveIndex(), history.length()], before);
    assert.equal(await wc.executeJavaScript("document.querySelector('input').value"), "draft");
    leave = true;
    await move();
    await waitUntil(
      () => prompts > 1 && !wc.isLoading() && wc.getURL() === base + path,
      4000,
      `${name}: Leave`,
    );
    assert.equal(prompts, 2);
    assert.equal(await wc.executeJavaScript("document.querySelector('input').value"), "");
  };
  await wc.loadURL(base + "/form");
  await check("link", () => wc.executeJavaScript("document.querySelector('a').click()"), "/next");
  await check("back", command("history-back-focused-web"), "/form");
  await check("forward", command("history-forward-focused-web"), "/next");
  await check("reload", command("reload-focused-web"), "/next");
  await check("URL", command("navigate-focused-web", base + "/form"), "/form");
  await check("POST", () => wc.executeJavaScript("document.forms[0].requestSubmit()"), "/submit");
  prompt.mock.restore();
}

export async function verifyWebDialogs(
  win: BrowserWindow,
  wc: WebContents,
  ui: WebContents,
  dir: string,
  strip: WebContents,
) {
  let transfer: ServerResponse | undefined;
  let posts = 0;
  const server = createServer((req, res) => {
    if (req.url === "/form" || req.url === "/next" || req.url === "/submit") {
      if (req.method === "POST") posts++;
      res.setHeader("Content-Type", "text/html");
      res.end(
        '<a href="/next">Next</a><form method="POST" action="/submit"><input name="text" autocomplete="off"></form>',
      );
      return;
    }
    if (req.url === "/retry") {
      res.end("recovered");
      return;
    }
    if (req.url === "/prompt") {
      res.setHeader("Content-Type", "text/html");
      res.end('<title>Form</title><script>window.answer=prompt("Name","initial")</script>');
      return;
    }
    if (req.url === "/file" || req.url === "/unknown") {
      res.setHeader("Content-Disposition", 'attachment; filename="test.bin"');
      if (req.url === "/file") {
        res.setHeader("Content-Length", 131072);
        transfer = res;
      }
      res.write(Buffer.alloc(65536));
      return;
    }
    res.end();
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address();
  assert.ok(addr && typeof addr !== "string");
  const base = "http://127.0.0.1:" + addr.port;
  const until = (expr: string) => waitUntil(() => ui.executeJavaScript(expr), 4000, expr);
  const session = wc.session;
  const file = join(dir, "test.bin");
  let saves = 0;
  const choosePath = (_event: Electron.Event, item: Electron.DownloadItem) => {
    item.setSavePath(saves++ ? join(dir, `test-${saves}.bin`) : file);
  };
  try {
    await wc.loadURL("about:blank");
    await wc.executeJavaScript('document.title="Previous document"');
    const loaded = wc.loadURL(base + "/prompt");
    await until('document.querySelector("#web-prompt")?.value === "initial"');
    await ui.executeJavaScript(
      'const field=document.querySelector("#web-prompt");field.value="答え";field.form.requestSubmit()',
    );
    await loaded;
    assert.equal(await wc.executeJavaScript("window.answer"), "答え");
    const entry: unknown = await ui.executeJavaScript(
      `window.komaDesktop.getWorkspace().then(s => s.sheets.flatMap(sheet => sheet.komas).find(k=>k.detail === ${JSON.stringify(base + "/prompt")}))`,
    );
    assert.ok(entry && typeof entry === "object" && "label" in entry);
    assert.equal(entry.label, new URL(base).host);
    const cancelled = wc.executeJavaScript('prompt("Cancel me")');
    await until('document.querySelector("[for=web-prompt]")?.textContent === "Cancel me"');
    await ui.executeJavaScript(
      'document.querySelector("#web-prompt").form.querySelector("button").click()',
    );
    assert.equal(await cancelled, null);
    let osDialogs = 0;
    mock.method(dialog, "showMessageBox", async () => {
      osDialogs++;
      return { response: 1, checkboxChecked: false };
    });
    const alertAndConfirm = wc.executeJavaScript('alert("Hello");confirm("Continue?")');
    await until(
      'document.querySelector("[aria-label=alert] .koma-confirm-body")?.textContent === "Hello"',
    );
    await ui.executeJavaScript(
      'document.querySelector("[aria-label=alert] button[type=submit]").click()',
    );
    await until(
      'document.querySelector("[aria-label=confirm] .koma-confirm-body")?.textContent === "Continue?"',
    );
    await ui.executeJavaScript(
      'document.querySelector("[aria-label=confirm] button[type=button]").click()',
    );
    assert.equal(await alertAndConfirm, false);
    assert.equal(osDialogs, 0);

    mock.method(win, "isFocused", () => true);
    await wc.executeJavaScript('new Notification("Ready", {body: "From test page"});true');
    await until(
      'document.querySelector(".notification-toast")?.textContent.includes("From test page")',
    );
    await ui.executeJavaScript('document.querySelector(".notification-toast button").click()');
    await until(
      "window.komaDesktop.getWorkspace().then(s => s.notifications[0]?.unread === false)",
    );

    let revealed = "";
    const syncSave = mock.method(dialog, "showSaveDialogSync", () => undefined);
    session.on("will-download", choosePath);
    mock.method(shell, "showItemInFolder", (path: string) => {
      revealed = path;
    });
    wc.downloadURL(base + "/file");
    const halfComplete = 'document.querySelector(".download-row progress")?.position === 0.5';
    await until(halfComplete);
    await ui.loadURL(ui.getURL());
    await until(halfComplete);

    wc.downloadURL(base + "/unknown");
    wc.downloadURL(base + "/unknown");
    await until(
      'document.querySelectorAll(".download-row").length === 3 && document.querySelectorAll(".download-row progress:not([value])").length === 2',
    );
    assert.equal(
      await ui.executeJavaScript(`(() => {
        const stack = document.querySelector("#toaster");
        const [first, second] = stack.querySelectorAll(".download-row");
        return getComputedStyle(stack).backgroundColor === "rgba(0, 0, 0, 0)" &&
          getComputedStyle(first).backgroundColor !== "rgba(0, 0, 0, 0)" &&
          getComputedStyle(second).backgroundColor !== "rgba(0, 0, 0, 0)" &&
          second.offsetTop > first.offsetTop + first.offsetHeight;
      })()`),
      true,
      "adjacent toasts use separate cards with a visible gap",
    );
    await ui.executeJavaScript('window.komaDesktop.showToast("Waiting result")');
    await until('document.querySelector("#toaster").textContent.includes("1 waiting")');
    await delay(SHORT_TOAST_DURATION_MS + 100);
    await until('document.querySelector("#toaster").textContent.includes("1 waiting")');

    await ui.executeJavaScript(
      'document.querySelectorAll(".download-row")[1].querySelector("button").click()',
    );
    await until('document.querySelectorAll(".download-row")[1]?.textContent.includes("Canceled")');
    await ui.executeJavaScript(
      'document.querySelectorAll(".download-row")[1].querySelector("[aria-label=Dismiss]").click()',
    );
    await until(
      'document.querySelector(".notification-toast")?.textContent.includes("Waiting result")',
    );
    await ui.executeJavaScript(
      'document.querySelectorAll(".download-row")[1].querySelector("button").click()',
    );
    assert.equal(syncSave.mock.callCount(), 0, "saving must not block the main process");
    assert.ok(transfer);
    transfer.end(Buffer.alloc(65536));
    await until('document.querySelector("#toaster").textContent.includes("Saved")');
    await ui.executeJavaScript('document.querySelector(".download-row button").click()');
    await waitUntil(() => revealed === file, 2000, "reveal saved file");
    await verifyNavigation(wc, ui, base);
    assert.equal(posts, 1);

    const form = base + "/form";
    await wc.loadURL(form);
    const fail = async (url: string, reason: string) => {
      await ui.executeJavaScript(
        `window.komaDesktop.executeCommand(${JSON.stringify({ op: "navigate-focused-web", target: url })})`,
      );
      await waitUntil(
        () =>
          strip.executeJavaScript(`(() => {
        const error = document.querySelector(".web-load-error");
        return error?.textContent.includes(${JSON.stringify(url)}) && error.textContent.includes(${JSON.stringify(reason)});
      })()`),
        4000,
        reason,
      );
      assert.equal(
        await ui.executeJavaScript(`window.komaDesktop.getWorkspace().then(s => {
        const sheet = s.sheets[s.activeSheetIndex];
        return sheet.komas.find(k => k.id === sheet.focusedKomaId).detail;
      })`),
        form,
      );
    };
    const recovered = (url: string) =>
      waitUntil(
        async () =>
          wc.getURL() === url &&
          !wc.isLoading() &&
          (await strip.executeJavaScript('!document.querySelector(".web-load-error")')) === true,
        4000,
        "recovered " + url,
      );
    const bad = "http://127.0.0.1:1/bad";
    await fail(bad, "ERR_UNSAFE_PORT");
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "edit-focused-url");
    await until(`document.querySelector(".palette-input")?.value === ${JSON.stringify(bad)}`);
    await ui.executeJavaScript(
      "window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))",
    );
    await strip.executeJavaScript(
      'document.querySelector(".web-load-actions button:last-child").click()',
    );
    await recovered(form);
    server.closeAllConnections();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    await fail(base + "/retry", "ERR_CONNECTION_REFUSED");
    await new Promise<void>((resolve) => server.listen(addr.port, "127.0.0.1", resolve));
    await strip.executeJavaScript(
      'document.querySelector(".web-load-actions button:first-child").click()',
    );
    await recovered(base + "/retry");
    assert.equal(await wc.executeJavaScript("document.body.innerText"), "recovered");
  } finally {
    session.off("will-download", choosePath);
    mock.restoreAll();
    server.closeAllConnections();
    server.close();
  }
}
