import { verifyWebDialogs } from "./web-dialogs-smoke.js";
import { waitUntil } from "../helpers/wait-until.js";
import { dialog, Menu } from "electron";
import assert from "node:assert/strict";
import { mock } from "node:test";
import { KomaId } from "../../src/platform/contract.js";
import { waitFor, type SmokeContext } from "./context.js";

export async function verifyWeb(ctx: SmokeContext) {
  const { win, stack, webRegistry, executeCommand } = ctx;
  const first = stack.active;
  const ui = stack.overlay.webContents;
  const web = executeCommand({ op: "create-koma", kind: "web", target: "about:blank" });
  const webId = web.snapshot.sheets[web.snapshot.activeSheetIndex]?.focusedKomaId;
  if (!webId) throw new Error("Missing Web Koma");
  await waitFor(
    () => first.scrollX > 0 && first.contentBoundsByKomaId.has(webId),
    "horizontal reveal",
  );
  const live = webRegistry.getRawView(webId);
  assert.ok(live);
  await live.webContents.loadURL("about:blank");
  await live.webContents.executeJavaScript("document.body.style.background = 'rgb(15, 92, 177)'");
  await live.webContents.executeJavaScript('window.login = window.open("", "login"); true');
  const popup = webRegistry.webManager.listStates().find((state) => state.openerKomaId === webId);
  assert.ok(popup);
  await waitFor(() => first.contentBoundsByKomaId.has(KomaId(popup.komaId)), "login popup");
  await live.webContents.executeJavaScript("window.login.close()");
  await waitFor(
    () =>
      !first.contentBoundsByKomaId.has(KomaId(popup.komaId)) &&
      !webRegistry.hasRawView(popup.komaId),
    "popup closed",
  );
  assert.equal(webRegistry.webManager.getState(popup.komaId), undefined);
  const guardedResult = executeCommand({
    op: "create-koma",
    kind: "web",
    target: "about:blank",
    focus: true,
  });
  assert.equal(guardedResult.status, "ok");
  const guarded = guardedResult.createdKomaId;
  assert.ok(guarded);
  await waitFor(() => first.contentBoundsByKomaId.has(guarded), "guarded Web Koma");
  const editor = webRegistry.getRawView(guarded)?.webContents;
  assert.ok(editor);
  await verifyWebDialogs(win, editor, ui, ctx.tempDir, first.strip.webContents);
  const origin = new URL(editor.getURL()).origin;
  webRegistry.permissions.setStoredPermission(origin, ["camera"], true);
  webRegistry.permissions.setStoredPermission(origin, ["microphone"], false);
  const menus: Menu[] = [];
  const popupMock = mock.method(Menu.prototype, "popup", function (this: Menu) {
    menus.push(this);
  });
  executeCommand({ op: "focus-koma", komaId: webId, reveal: false });
  const selected = (id: string) =>
    ui.executeJavaScript(`window.komaDesktop.getWorkspace().then(s =>
    s.sheets[s.activeSheetIndex].focusedKomaId === ${JSON.stringify(id)})`);
  await waitUntil(() => selected(webId), 3000, "focus other Web Koma");
  assert.equal(
    await first.strip.webContents.executeJavaScript(`(() => {
    const card = document.querySelector('section[data-koma-id="${guarded}"]');
    const button = card.querySelector(".web-header-menu");
    const unhandled = button.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true }));
    button.click();
    return unhandled && !document.querySelector('section:has([data-koma-kind="terminal"]) .web-header-menu');
  })()`),
    true,
    "the menu button skips header dragging and is Web-only",
  );
  await waitFor(() => menus.length === 1, "Web header menu");
  popupMock.mock.restore();
  const menu = menus[0];
  assert.ok(menu);
  assert.equal(await selected(guarded), true);
  const clickMenuItem = (label: string) => {
    const item = menu.items.find((entry) => entry.label === label);
    assert.ok(item);
    // Electron declares MenuItem.click as Function, even for a no-argument handler.
    // oxlint-disable-next-line typescript/no-unsafe-call
    item.click();
  };
  const reload = mock.method(editor, "reload", () => {});
  const hardReload = mock.method(editor, "reloadIgnoringCache", () => {});
  clickMenuItem("Reload");
  assert.equal(reload.mock.callCount(), 1);
  assert.equal(hardReload.mock.callCount(), 0);
  clickMenuItem("Reload Ignoring Cache");
  assert.equal(reload.mock.callCount(), 1);
  assert.equal(hardReload.mock.callCount(), 1);
  reload.mock.restore();
  hardReload.mock.restore();
  const permissions = menu.items.find((item) => item.label === "Site Permissions")?.submenu;
  assert.ok(permissions);
  assert.equal(permissions.items[0]?.label, origin);
  assert.ok(permissions.items.some((item) => item.label === "Camera: Allowed"));
  assert.ok(!permissions.items.some((item) => item.label.includes("Notification")));
  const reset = permissions.items.find((item) => item.label === "Microphone: Blocked")?.submenu
    ?.items[0];
  assert.equal(reset?.label, "Reset to Ask");
  // Electron declares MenuItem.click as Function, even for a no-argument handler.
  // oxlint-disable-next-line typescript/no-unsafe-call
  reset?.click();
  assert.equal(
    webRegistry.permissions.getStoredPermission(origin, "media", { mediaTypes: ["audio"] }),
    null,
  );
  clickMenuItem("Edit URL");
  await waitUntil(
    () =>
      ui.executeJavaScript(
        `document.querySelector(".palette-input")?.value === ${JSON.stringify(editor.getURL())}`,
      ),
    3000,
    "edit clicked Web Koma URL",
  );
  await ui.executeJavaScript(
    "window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))",
  );
  await editor.loadURL("about:blank");
  assert.equal(webRegistry.permissions.sitePermissions(editor.getURL()), null);
  await editor.executeJavaScript(
    `new Promise(resolve => {
      document.body.textContent = "draft";
      const frame = document.createElement("iframe");
      frame.srcdoc = "<input>";
      frame.onload = () => {
        window.childChecks = 0;
        frame.contentWindow.addEventListener("beforeunload", event => {
          window.childChecks++;
          event.preventDefault();
        });
        resolve(true);
      };
      document.body.append(frame);
    })`,
    true,
  );
  let osSyncDialogs = 0;
  mock.method(dialog, "showMessageBoxSync", () => ++osSyncDialogs);
  try {
    executeCommand({ op: "close-focused-koma" });
    await waitUntil(
      () => ui.executeJavaScript('Boolean(document.querySelector("[aria-label=beforeunload]"))'),
      4000,
      "cancel close modal",
    );
    await ui.executeJavaScript(
      'document.querySelector("[aria-label=beforeunload] button[type=button]").click()',
    );
    await waitUntil(
      () => ui.executeJavaScript('!document.querySelector("[aria-label=beforeunload]")'),
      4000,
      "cancel close dismissed",
    );
    assert.equal(await editor.executeJavaScript("document.body.textContent"), "draft");
    assert.equal(await editor.executeJavaScript("window.childChecks"), 1);

    // One Stay keeps the entire Sheet, even when both parent and child object.
    const guard = `window.checks = 0; window.onbeforeunload = () => { window.checks++; return "draft"; }; true`;
    await editor.executeJavaScript(guard);
    await live.webContents.executeJavaScript(guard);
    const closing = ui.executeJavaScript(
      `window.komaDesktop.getWorkspace().then(s => {
        const sheet = s.sheets[s.activeSheetIndex];
        return window.komaDesktop.executeCommand({
          op: "close-sheet", sheetId: sheet.id, komaIds: sheet.komas.map(k => k.id)
        });
      })`,
    );
    await waitUntil(
      () => ui.executeJavaScript('!!document.querySelector("[aria-label=beforeunload]")'),
      4000,
      "Sheet close modal",
    );
    await ui.executeJavaScript(
      'document.querySelector("[aria-label=beforeunload] button[type=button]").click()',
    );
    await closing;
    assert.equal(await live.webContents.executeJavaScript("window.checks"), 1);
    assert.deepEqual(await editor.executeJavaScript("[window.checks, window.childChecks]"), [1, 2]);
    await live.webContents.executeJavaScript("window.onbeforeunload = null");
    executeCommand({ op: "close-koma", komaId: guarded });
    await waitUntil(
      () => ui.executeJavaScript('Boolean(document.querySelector("[aria-label=beforeunload]"))'),
      4000,
      "confirm close modal",
    );
    await ui.executeJavaScript(
      'document.querySelector("[aria-label=beforeunload] button[type=submit]").click()',
    );
    await waitFor(
      () => !first.contentBoundsByKomaId.has(guarded) && !webRegistry.hasRawView(guarded),
      "confirm close",
    );
    assert.equal(osSyncDialogs, 0);
  } finally {
    mock.restoreAll();
  }
  const header = (selector: string) =>
    first.strip.webContents.executeJavaScript(`new Promise((resolve, reject) => {
      const until = performance.now() + 2000;
      const check = () => {
        const element = document.querySelector('.koma-card[data-koma-id="${webId}"] .koma-header' + ${JSON.stringify(selector)});
        if (element) resolve(element.textContent);
        else if (performance.now() > until) reject(new Error("Missing header " + ${JSON.stringify(selector)}));
        else setTimeout(check, 15);
      };
      check();
    })`);
  live.webContents.emit("did-start-loading");
  await header(".is-loading");
  live.webContents.emit("did-stop-loading");
  await header(":not(.is-loading)");
  await ui.executeJavaScript(
    `window.komaDesktop.executeCommand({op: "apply-program-status", komaId: ${JSON.stringify(webId)}, statusState: "working", statusId: "load"})`,
  );
  await header(' .status-dot[data-state="working"]');
  if (webRegistry.bridges.isVimiumEnabled(webId, "about:blank")) {
    await ui.executeJavaScript('window.komaDesktop.executeCommand({op: "toggle-vimium"})');
  }
  assert.equal(await header(" .koma-header-vimium"), "[Vimium OFF]");
  return { webId, live };
}
