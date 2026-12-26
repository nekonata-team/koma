import assert from "node:assert/strict";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { app, BrowserWindow, webContents } from "electron";
import { waitUntil } from "./wait-until.js";

const find = (suffix: string) =>
  webContents.getAllWebContents().find((wc) => wc.getURL().endsWith(suffix));
const button = (label: string) =>
  `Array.from(document.querySelectorAll("button")).find(b => b.textContent.trim() === "${label}")`;

async function run(): Promise<void> {
  const dir = process.env.KOMA_STATE_DIR;
  assert.ok(dir);
  await import("../src/app/main.js");
  await waitUntil(
    async () =>
      (await find("/overlay.html")?.executeJavaScript("document.body.dataset.ready")) === "true",
    10_000,
    "workspace ready",
  );
  const ui = find("/overlay.html");
  const win = BrowserWindow.getAllWindows()[0];
  assert.ok(ui && win);
  const target = pathToFileURL(join(dir, "dirty.html")).href;
  await ui.executeJavaScript(
    `window.komaDesktop.executeCommand(${JSON.stringify({ op: "create-koma", kind: "web", target, focus: true })})`,
  );
  await waitUntil(() => !!find("/dirty.html"), 5000, "Web Koma");
  const page = find("/dirty.html");
  assert.ok(page);
  await page.executeJavaScript(`
    window.checks = 0;
    window.addEventListener("beforeunload", event => {
      window.checks++;
      event.preventDefault();
    });
  `);
  const state = (): Promise<unknown> =>
    ui.executeJavaScript(`(async () => {
    const { sheets, drawer, activeSheetIndex } = await window.komaDesktop.getWorkspace();
    const terminal = sheets[activeSheetIndex].focusedKomaId;
    if (sheets.length !== 2 || drawer.length !== 1 || !terminal) throw new Error("Incomplete workspace");
    return [sheets.map(sheet => sheet.id), drawer[0].id, terminal];
  })()`);
  await ui.executeJavaScript(`(async () => {
    const api = window.komaDesktop;
    await api.executeCommand({ op: "stow-focused-to-drawer" });
    await api.executeCommand({ op: "add-sheet" });
    await api.executeCommand({ op: "create-koma", kind: "terminal", focus: true });
  })()`);
  const before = await state();

  const choose = async (label: string, checks: number) => {
    await waitUntil(() => ui.executeJavaScript(`!!${button(label)}`), 5000, label);
    assert.equal(await page.executeJavaScript("window.checks"), checks);
    if (label === "Leave") app.once("will-quit", () => console.log("confirmed Leave"));
    await ui.executeJavaScript(`${button(label)}.click()`);
  };

  app.quit();
  app.quit();
  win.close();
  await choose("Stay", 1);
  await waitUntil(() => ui.executeJavaScript(`!${button("Stay")}`), 5000, "dismiss Stay");
  assert.deepEqual(await state(), before);
  const strips = webContents
    .getAllWebContents()
    .filter((wc) => wc.getURL().endsWith("/strip.html"));
  const sent = await Promise.all(
    strips.map((strip) =>
      strip.executeJavaScript(`(async () => {
    const terminal = document.querySelector('[data-koma-kind="terminal"]');
    if (!terminal) return false;
    await window.komaDesktop.terminalSurface(terminal.dataset.komaId, { kind: "text", text: "echo ready" });
    return true;
  })()`),
    ),
  );
  assert.ok(sent.includes(true));
  win.close();
  app.quit();
  await choose("Leave", 2);
}

void run().catch((error: unknown) => {
  console.error(error);
  app.exit(1);
});
