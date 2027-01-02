import assert from "node:assert/strict";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { app, BrowserWindow, webContents } from "electron";
import { isObjectRecord } from "../../src/shared/record.js";
import { waitUntil } from "../helpers/wait-until.js";

const find = (suffix: string) =>
  webContents.getAllWebContents().find((wc) => wc.getURL().endsWith(suffix));
const button = (label: string) =>
  `Array.from(document.querySelectorAll("button")).find(b => b.textContent.trim() === "${label}")`;

async function run(): Promise<void> {
  const dir = process.env.KOMA_STATE_DIR;
  assert.ok(dir);
  await import("../../src/app/main.js");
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
    window.onbeforeunload = () => {
      window.checks++;
      return "draft";
    };
    true;
  `);
  const state = async (): Promise<[string[], string, string]> => {
    const raw: unknown = await ui.executeJavaScript(`(async () => {
      const { sheets, drawer, activeSheetIndex } = await window.komaDesktop.getWorkspace();
      const activeSheet = sheets[activeSheetIndex];
      return {
        activeSheetIndex,
        sheetIds: sheets.map((sheet) => sheet.id),
        drawerIds: drawer.map((item) => item.id),
        focusedKomaId: activeSheet ? activeSheet.focusedKomaId : null,
      };
    })()`);
    assert.ok(isObjectRecord(raw), `Unexpected workspace snapshot: ${String(raw)}`);
    const detail = JSON.stringify(raw);
    const { sheetIds, drawerIds, focusedKomaId } = raw;
    assert.ok(
      Array.isArray(sheetIds) && sheetIds.every((id): id is string => typeof id === "string"),
      `Expected sheetIds string[]: ${detail}`,
    );
    assert.ok(
      Array.isArray(drawerIds) && drawerIds.every((id): id is string => typeof id === "string"),
      `Expected drawerIds string[]: ${detail}`,
    );
    assert.equal(sheetIds.length, 2, `Expected 2 sheets: ${detail}`);
    assert.equal(drawerIds.length, 1, `Expected 1 drawer item: ${detail}`);
    const [drawerId] = drawerIds;
    assert.ok(drawerId !== undefined, `Expected drawer item ID: ${detail}`);
    assert.ok(
      typeof focusedKomaId === "string" && focusedKomaId.length > 0,
      `Expected focused terminal Koma: ${detail}`,
    );
    return [sheetIds, drawerId, focusedKomaId];
  };
  const setupResults: unknown = await ui.executeJavaScript(`(async () => {
    const api = window.komaDesktop;
    const stowed = await api.executeCommand({ op: "stow-focused-to-drawer" });
    const added = await api.executeCommand({ op: "add-sheet" });
    const created = await api.executeCommand({ op: "create-koma", kind: "terminal", focus: true });
    return { stowed, added, created };
  })()`);
  assert.ok(setupResults && typeof setupResults === "object", "Expected setup command responses");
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
