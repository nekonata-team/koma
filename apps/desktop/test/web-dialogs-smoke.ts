import { dialog, shell, type BrowserWindow, type WebContents } from "electron";
import assert from "node:assert/strict";
import { createServer, type ServerResponse } from "node:http";
import { join } from "node:path";
import { mock } from "node:test";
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
    const entry = await ui.executeJavaScript(
      `window.komaDesktop.getWorkspace().then(s => s.sheets.flatMap(sheet => sheet.komas).find(k=>k.detail === ${JSON.stringify(base + "/prompt")}))`,
    );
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
    mock.method(dialog, "showSaveDialogSync", () => (saves++ ? join(dir, "second.bin") : file));
    mock.method(shell, "showItemInFolder", (path: string) => {
      revealed = path;
    });
    wc.downloadURL(base + "/file");
    await until('document.querySelector("#toaster").textContent.includes("50%")');
    await until('document.querySelector(".download-row button").getBoundingClientRect().width > 0');
    wc.downloadURL(base + "/unknown");
    await until(
      'document.querySelectorAll(".download-row").length===2 && document.querySelector("#toaster").textContent.includes("Downloading…")',
    );
    await ui.executeJavaScript('document.querySelectorAll(".download-row button")[1].click()');
    await until('document.querySelector("#toaster").textContent.includes("Canceled")');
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
