import { dialog, shell, type BrowserWindow, type WebContents } from "electron";
import assert from "node:assert/strict";
import { createServer, type ServerResponse } from "node:http";
import { join } from "node:path";
import { mock } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { SHORT_TOAST_DURATION_MS } from "../src/features/overlays/toast-timing.shared.js";
import { waitUntil } from "./wait-until.js";

export async function verifyWebDialogs(
  win: BrowserWindow,
  wc: WebContents,
  ui: WebContents,
  dir: string,
) {
  let transfer: ServerResponse | undefined;
  const server = createServer((req, res) => {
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
      "window.komaDesktop.getWorkspace().then(s => s.notifications.at(-1)?.unread === false)",
    );

    let revealed = "";
    const file = join(dir, "test.bin");
    let saves = 0;
    mock.method(dialog, "showSaveDialogSync", () =>
      saves++ ? join(dir, `test-${saves}.bin`) : file,
    );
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
    assert.ok(transfer);
    transfer.end(Buffer.alloc(65536));
    await until('document.querySelector("#toaster").textContent.includes("Saved")');
    await ui.executeJavaScript('document.querySelector(".download-row button").click()');
    await waitUntil(() => revealed === file, 2000, "reveal saved file");
  } finally {
    mock.restoreAll();
    server.closeAllConnections();
    server.close();
  }
}
