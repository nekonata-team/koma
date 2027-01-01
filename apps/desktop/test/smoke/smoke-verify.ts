import { loadNativeBridge, loadTerminalBridge } from "../../src/platform/native.js";
import { resolveWebUrl } from "../../src/features/workspace/host-actions.main.js";
import { verifyWebDialogs } from "./web-dialogs-smoke.js";
import { waitUntil } from "../helpers/wait-until.js";
import { isObjectRecord } from "../../src/shared/record.js";
import { verifyOverviewGestures } from "./overview-gestures.js";
import { clipboard, dialog, Menu, nativeImage, type BrowserWindow } from "electron";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { mock } from "node:test";
import type { SheetStack } from "../../src/features/sheet/sheet-stack.main.js";
import type { TerminalManager } from "../../src/features/terminal/terminal-manager.main.js";
import type { WebKomaRegistry } from "../../src/features/web/web-koma-registry.main.js";
import type { WorkspaceReconciler } from "../../src/features/workspace/reconciler.main.js";
import {
  DESKTOP_IPC_CHANNEL,
  KomaId,
  type DesktopCommandRequest,
  type DesktopCommandResult,
} from "../../src/shared/contract.js";

export interface SmokeContext {
  tempDir: string;
  win: BrowserWindow;
  stack: SheetStack;
  webRegistry: WebKomaRegistry;
  terminals: TerminalManager;
  reconciler: WorkspaceReconciler;
  executeCommand: (req: DesktopCommandRequest) => DesktopCommandResult;
}

const waitFor = (condition: () => boolean, what: string) =>
  waitUntil(condition, 3000, `smoke check: ${what}`, 10);

export async function runSmokeViewIsolationCheck(webRegistry: WebKomaRegistry): Promise<void> {
  const native = loadNativeBridge();
  const resolve = (input: string) => resolveWebUrl(input, native, "brave");
  for (const [input, expected] of [
    ["localhost:3000/app", "http://localhost:3000/app"],
    ["127.0.0.1:5173", "http://127.0.0.1:5173"],
    ["example.test:8080", "http://example.test:8080"],
    ["[::1]:8080/path", "http://[::1]:8080/path"],
    [String.raw`C:\Temp\a.html`, "file:///C:/Temp/a.html"],
    ["app://callback?code=test", "app://callback?code=test"],
    ["org.example.app:/callback?code=test", "org.example.app:/callback?code=test"],
  ] as const) {
    assert.equal(resolve(input), expected, input);
  }
  for (const query of ["two words", "site:example.org test", "site:example.org"]) {
    const search = new URL(resolve(query));
    assert.equal(search.hostname, "search.brave.com", query);
    assert.equal(search.searchParams.get("q"), query);
  }
  const { views, webManager } = webRegistry;
  const smokeWeb1 = KomaId("smoke-web-1");
  views.createView(smokeWeb1, "about:blank", { x: 0, y: 0, width: 320, height: 240 });
  const rawView = webRegistry.getRawView(smokeWeb1);
  if (!rawView) {
    throw new Error("Smoke check failed: WebContentsView was not created");
  }
  await rawView.webContents.loadURL("about:blank");
  const leaked: unknown = await rawView.webContents.executeJavaScript(
    "({ hasKomaDesktop: typeof window.komaDesktop !== 'undefined', " +
      "hasProcess: typeof process !== 'undefined', " +
      "hasRequire: typeof require !== 'undefined' })",
  );
  if (
    !isObjectRecord(leaked) ||
    leaked.hasKomaDesktop !== false ||
    leaked.hasProcess !== false ||
    leaked.hasRequire !== false
  ) {
    throw new Error(
      `Smoke check failed: isolated web view leaked globals: ${JSON.stringify(leaked)}`,
    );
  }
  const webdriver: unknown = await rawView.webContents.executeJavaScript("navigator.webdriver");
  if (webdriver !== false) {
    throw new Error(
      `Smoke check failed: expected navigator.webdriver=false, got ${String(webdriver)}`,
    );
  }

  const wc = rawView.webContents;
  wc.debugger.attach();
  try {
    await wc.debugger.sendCommand("Emulation.setPageScaleFactor", { pageScaleFactor: 2 });
    const scale = () => wc.executeJavaScript("visualViewport.scale");
    await waitUntil(async () => (await scale()) > 1, 2000, "pinch zoom enabled");
    webManager.resetZoom(smokeWeb1);
    await waitUntil(async () => (await scale()) === 1, 2000, "reset pinch zoom");
  } finally {
    wc.debugger.detach();
  }

  const stowed = views.setPlacement(smokeWeb1, "drawer");
  if (!stowed || stowed.state !== "stowed" || stowed.disposed) {
    throw new Error("Smoke check failed: drawer stow did not preserve view");
  }
  const restored = views.setPlacement(smokeWeb1, "sheet", {
    bounds: { x: 0, y: 0, width: 320, height: 240 },
  });
  if (!restored || restored.state !== "active" || restored.visibility !== "visible") {
    throw new Error("Smoke check failed: sheet restore did not reactivate view");
  }
  if (!views.closeView(smokeWeb1) || views.closeView(smokeWeb1)) {
    throw new Error("Smoke check failed: closeView did not enforce single-release");
  }
  if (webRegistry.hasRawView(smokeWeb1) || webManager.getState(smokeWeb1)) {
    throw new Error("Smoke check failed: closed Web Koma still registered");
  }
}

async function verifyTerminalImage(): Promise<void> {
  const terminal = loadTerminalBridge();
  const komaId = "smoke-image";
  terminal.terminalSpawn({
    komaId,
    cols: 80,
    rows: 24,
    cellPxW: 8,
    cellPxH: 16,
    bounds: { x: 0, y: 0, width: 640, height: 384, dpiScale: 1 },
    shell: "/bin/sh",
    // Kitty graphics: one RGBA pixel.
    command: "printf '\\033_Ga=T,f=32,s=1,v=1,i=42;AQID/w==\\033\\\\'; read -r done",
  });
  try {
    await waitFor(() => {
      const image = terminal.terminalPoll(komaId, true).frame?.images[0];
      if (!image) return false;
      assert.ok(image.rgba instanceof Uint8Array);
      assert.deepEqual([...image.rgba], [1, 2, 3, 255]);
      return true;
    }, "terminal image bytes");
  } finally {
    terminal.terminalClose(komaId);
  }
}

export async function runSmokeEndToEnd(ctx: SmokeContext): Promise<void> {
  await verifyTerminalImage();
  const { win, stack, webRegistry, terminals, reconciler, executeCommand } = ctx;
  const ui = stack.overlay.webContents;

  const ready: unknown = await ui.executeJavaScript(
    "new Promise((resolve) => {" +
      "const check = () => {" +
      "  const state = document.body.dataset.ready;" +
      "  if (state === 'true' || state === 'error') return resolve(state);" +
      "  setTimeout(check, 20);" +
      "};" +
      "setTimeout(() => resolve('timeout'), 3000);" +
      "check();" +
      "})",
  );
  if (ready !== "true") {
    throw new Error(`Smoke check failed: renderer ready state=${String(ready)}`);
  }

  await ui.executeJavaScript(`window.komaDesktop.executeCommand({
    op: 'palette-open', target: ${JSON.stringify(":terminal /tmp printf '\\033[H\\033[48;2;253;17;19m \\033[0m https://example.com '; read -r answer; test \"$answer\" = ok && printf '\\033[H\\033[48;2;100;17;19m \\033[0m'; read -r next; printf '\\033[H\\033[48;2;42;17;19m \\033[0m'; read -r finish")},
  })`);
  reconciler.publishChange();
  const painted = (red: number) =>
    stack.active.strip.webContents.executeJavaScript(`(async () => {
    const timeout = performance.now() + 3000;
    while (performance.now() < timeout) {
      const canvas = document.querySelector('canvas[data-terminal-id]');
      const ctx = canvas?.getContext('2d');
      const p = Math.round(5 * devicePixelRatio);
      const pixel = ctx?.getImageData(p, p, 1, 1).data;
      if (pixel?.[0] === ${red} && pixel[1] === 17 && pixel[2] === 19) return true;
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    return false;
  })()`);
  if (!(await painted(253))) {
    throw new Error("Smoke check failed: terminal did not paint the PTY output");
  }

  const cursors: unknown = await stack.active.strip.webContents.executeJavaScript(`(async () => {
    const canvas = document.querySelector("canvas[data-terminal-id]");
    const rect = canvas.getBoundingClientRect();
    const mac = navigator.platform.startsWith("Mac");
    canvas.dispatchEvent(new PointerEvent("pointermove", {
      clientX: rect.left + 60, clientY: rect.top + 6, metaKey: mac, ctrlKey: !mac,
    }));
    const until = performance.now() + 2000;
    while (canvas.style.cursor !== "pointer" && performance.now() < until)
      await new Promise(resolve => setTimeout(resolve, 10));
    const hover = canvas.style.cursor;
    window.dispatchEvent(new KeyboardEvent("keyup", { key: mac ? "Meta" : "Control" }));
    return [hover, canvas.style.cursor];
  })()`);
  assert.deepEqual(cursors, ["pointer", "text"]);

  const first = stack.active;
  const terminalId = first.contentBoundsByKomaId.keys().next().value;
  if (!terminalId) throw new Error("Missing terminal viewport");
  const copyOnSelect = terminals.copyOnSelect;
  let selection = "";
  mock.method(clipboard, "writeText", async (text: string) => {
    selection = text;
  });
  try {
    terminals.copyOnSelect = true;
    await first.strip.webContents.executeJavaScript(`(async () => {
      const canvas = document.querySelector("canvas[data-terminal-id]");
      for (const action of ["press", "release"]) {
        await window.komaDesktop.terminalSurface(canvas.dataset.terminalId, {
          kind: "mouse", taps: 2, input: {
            action, button: "left", anyButtonPressed: action === "press",
            x: 32, y: 0, cellWidthPx: 8, cellHeightPx: 16, widthPx: canvas.width, heightPx: canvas.height,
            mods: { shift: false, alt: false, logo: false, control: false },
          },
        });
      }
    })()`);
    assert.match(selection, /https/);
  } finally {
    terminals.copyOnSelect = copyOnSelect;
    mock.restoreAll();
  }
  await first.strip.webContents.executeJavaScript(`(() => {
    const input = document.querySelector(".terminal-ime");
    input.value = "ok";
    input.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
    for (const type of ["keydown", "keyup"])
      input.dispatchEvent(new KeyboardEvent(type, { code: "Enter", key: "Enter", bubbles: true }));
  })()`);
  assert.ok(await painted(100), "one Enter must submit committed terminal text");
  executeCommand({
    op: "set-koma-width",
    komaId: KomaId(terminalId),
    width: win.getContentBounds().width - 100,
  });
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
  const guarded = executeCommand({
    op: "create-koma",
    kind: "web",
    target: "about:blank",
    focus: true,
  }).createdKomaId;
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
  ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
  await waitFor(() => stack.modal, "Palette");
  if (
    !first.group.children.includes(live) ||
    !live.getVisible() ||
    win.contentView.children.at(-1) !== stack.overlay
  ) {
    throw new Error("Palette displaced the live Web view");
  }
  terminals.writeInput(terminalId, "ok\r");
  if (!(await painted(42))) throw new Error("Palette paused terminal rendering");
  await ui.executeJavaScript(
    "window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))",
  );
  await waitFor(() => !stack.modal, "Palette dismissal");

  const filePath = join(ctx.tempDir, "capture.png");
  let copied: Electron.ClipboardItem[] = [];
  mock.method(dialog, "showSaveDialog", async () => ({ canceled: false, filePath }));
  mock.method(clipboard, "write", async (items: Electron.ClipboardItem[]) => {
    copied = items;
  });
  try {
    // Each capture changes the same focused Koma, modal and clipboard.
    /* oxlint-disable no-await-in-loop */
    for (const [id, rgb] of [
      [webId, [15, 92, 177]],
      [terminalId, [42, 17, 19]],
    ] as const) {
      await ui.executeJavaScript(
        `window.komaDesktop.executeCommand({op:"focus-koma", komaId:${JSON.stringify(id)}})`,
      );
      await waitFor(() => first.contentBoundsByKomaId.has(id), "screenshot target");
      const frame = first.contentBoundsByKomaId.get(id);
      assert.ok(frame);
      for (const command of ["Screenshot koma", "Copy koma screenshot"]) {
        ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
        await waitFor(() => stack.modal, "screenshot Palette");
        await ui.executeJavaScript(`(() => {
          const input = document.querySelector(".palette-input");
          input.value = "> ${command}";
          input.dispatchEvent(new Event("input", { bubbles: true }));
          window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
        })()`);
        await waitFor(() => !stack.modal, command);
        let data: Buffer;
        if (command === "Screenshot koma") data = await readFile(filePath);
        else {
          const item = copied.pop();
          assert.ok(item);
          data = Buffer.from(await (await item.getType("image/png")).arrayBuffer());
        }
        const image = nativeImage.createFromBuffer(data);
        const { width, height } = image.getSize();
        const scale: number = width / Math.round(frame.width);
        assert.ok(scale >= 1 && Math.abs(height - Math.round(frame.height) * scale) < 2);
        const p = Math.round(5 * scale);
        const [b, g, r] = image.toBitmap().subarray((p * width + p) * 4);
        assert.deepEqual([r, g, b], rgb, command);
      }
    }
    /* oxlint-enable no-await-in-loop */
  } finally {
    mock.restoreAll();
  }
  executeCommand({ op: "add-sheet" });
  await waitFor(() => stack.active !== first && !!stack.previousId, "sheet slide");
  if (!first.group.getVisible() || !live.getVisible()) {
    throw new Error("Outgoing Sheet disappeared during slide");
  }
  executeCommand({ op: "switch-sheet", index: 0 });
  await waitFor(() => stack.active === first && !stack.previousId, "slide reversal");
  if (first.group.getBounds().y !== 0 || !first.group.children.includes(live)) {
    throw new Error("Sheet did not settle");
  }
  stack.scroll(80);
  const savedScrollX = first.scrollX;
  assert.ok(savedScrollX > 0);
  // Let each Sheet transition settle before switching again.
  /* oxlint-disable no-await-in-loop */
  for (const index of [1, 2, 0]) {
    if (index === 2) executeCommand({ op: "add-sheet" });
    else executeCommand({ op: "switch-sheet", index });
    await waitFor(() => stack.active.index === index && !stack.previousId, "Sheet switch");
  }
  /* oxlint-enable no-await-in-loop */
  assert.equal(stack.active.scrollX, savedScrollX, "Sheet lost its horizontal scroll position");

  // Switching to a fresh Sheet and creating a new terminal must focus `.terminal-ime` without clicking.
  executeCommand({ op: "switch-sheet", index: 2 });
  await waitFor(() => stack.active.index === 2 && !stack.previousId, "switch to Sheet 2");
  await ui.executeJavaScript(`window.komaDesktop.executeCommand({
    op: 'palette-open', target: ${JSON.stringify(":terminal /tmp printf '\\033[H\\033[48;2;77;88;99m \\033[0m'; read -r line; test \"$line\" = hi && printf '\\033[H\\033[48;2;11;22;33m \\033[0m'; sleep 5")},
  })`);
  reconciler.publishChange();
  const sheet2Painted = (r: number, g: number, b: number) =>
    stack.active.strip.webContents.executeJavaScript(`(async () => {
    const timeout = performance.now() + 3000;
    while (performance.now() < timeout) {
      const canvas = document.querySelector('canvas[data-terminal-id]');
      const ctx = canvas?.getContext('2d');
      const p = Math.round(5 * devicePixelRatio);
      const pixel = ctx?.getImageData(p, p, 1, 1).data;
      if (pixel?.[0] === ${r} && pixel[1] === ${g} && pixel[2] === ${b}) return true;
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    return false;
  })()`);
  assert.ok(await sheet2Painted(77, 88, 99), "new terminal on switched Sheet did not paint");
  const activeFocused: unknown = await stack.active.strip.webContents
    .executeJavaScript(`(async () => {
    const until = performance.now() + 2000;
    while (performance.now() < until) {
      if (document.activeElement?.classList.contains("terminal-ime")) return true;
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    return false;
  })()`);
  assert.ok(activeFocused, "newly created terminal must focus .terminal-ime automatically");
  await stack.active.strip.webContents.executeJavaScript(`(() => {
    const input = document.activeElement;
    input.value = "hi";
    input.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
    for (const type of ["keydown", "keyup"])
      input.dispatchEvent(new KeyboardEvent(type, { code: "Enter", key: "Enter", bubbles: true }));
  })()`);
  assert.ok(await sheet2Painted(11, 22, 33), "typing into focused new terminal must reach PTY");

  // Reopening a closed terminal must spawn a fresh PTY session.
  const closedSheet2Id = stack.active.contentBoundsByKomaId.keys().next().value;
  assert.ok(closedSheet2Id);
  executeCommand({ op: "close-koma", komaId: KomaId(closedSheet2Id) });
  await waitFor(() => !terminals.getSnapshot(closedSheet2Id), "close terminal before reopen");
  const reopened = executeCommand({ op: "reopen-closed-koma" });
  const reopenedId = reopened.snapshot.sheets[reopened.snapshot.activeSheetIndex]?.focusedKomaId;
  assert.ok(reopenedId && terminals.getSnapshot(reopenedId), "reopened terminal must spawn PTY");

  executeCommand({ op: "switch-sheet", index: 0 });
  await waitFor(() => stack.active.index === 0 && !stack.previousId, "return to Sheet 0");
  await verifyOverviewGestures(ui);
}
