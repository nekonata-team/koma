import { waitUntil } from "./wait-until.js";
import assert from "node:assert/strict";
import { app, ipcMain, session, type IpcMainInvokeEvent, type WebContents } from "electron";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { attachToastStack } from "../src/features/overlays/toast-stack.main.js";
import { SheetStack } from "../src/features/sheet/sheet-stack.main.js";
import { createDesktopIpcHandler } from "../src/platform/ipc-handler.js";
import {
  DesktopLifecycleCoordinator,
  ViewLifecycleManager,
  syncWebViewsAndTerminals,
} from "../src/features/workspace/lifecycle.main.js";
import { loadNativeBridge, loadTerminalBridge } from "../src/platform/native.js";
import { TerminalManager } from "../src/features/terminal/terminal-manager.main.js";
import { attachWebDialogs } from "../src/features/web/dialogs.main.js";
import { WebBridgeManager } from "../src/features/web/web-bridges.main.js";
import { WebPermissionManager } from "../src/features/web/web-permissions.main.js";
import { isObjectRecord } from "../src/shared/record.js";
import {
  createIsolatedWebView,
  createMainWindow,
  overlayUiUrl,
  stripUiUrl,
  wrapWebContentsView,
  sheetContainer,
} from "../src/platform/window.js";
import {
  DESKTOP_IPC_CHANNEL,
  INSTALL_KOMA_SKILL_COMMAND,
  KomaId,
  isHostAction,
  toNativeCommandRequest,
  type DesktopCommandRequest,
  type DesktopCommandResult,
  type SurfaceBounds,
} from "../src/shared/contract.js";

const tempRoot = mkdtempSync(join(tmpdir(), "koma-overlays-e2e-"));
const tempUserData = join(tempRoot, "electron-user-data");
const cfgPath = join(tempRoot, "config.toml");
writeFileSync(cfgPath, '[aliases]\ngh = "https://github.com"\n', "utf8");
app.setPath("userData", tempUserData);
app.dock?.hide();

async function run(): Promise<void> {
  let step = "init";
  let coordinator: DesktopLifecycleCoordinator | null = null;
  let terminalManager: TerminalManager | null = null;
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let cleanupError: unknown;

  try {
    const native = loadNativeBridge();
    const terminalBridge = loadTerminalBridge();

    const started = native.startDesktopSession({
      private: true,
      stateDir: tempRoot,
      configPath: cfgPath,
    });
    const browsing = session.fromPartition(started.webPartition);
    new WebPermissionManager({ stateDir: tempRoot, isPrivate: true }).attachToSession(browsing);
    new WebBridgeManager().attachDocumentStart(browsing, ipcMain);
    const sid = started.sessionId;
    const win = createMainWindow({ show: false });
    win.hide();
    const stack = new SheetStack(win, () => {});
    const ui = stack.overlay.webContents;
    attachToastStack(win, ui, overlayUiUrl());
    const dialogs = attachWebDialogs(win, ui, overlayUiUrl());
    const webContents = new Map<string, WebContents>();

    const defaultBounds: SurfaceBounds = { ...win.getContentBounds(), x: 0, y: 0, dpiScale: 1 };
    const views = new ViewLifecycleManager({
      partition: started.webPartition,
      container: sheetContainer(stack),
      createView: (komaId, partition, url) => {
        const raw = createIsolatedWebView(partition);
        webContents.set(komaId, raw.webContents);
        raw.webContents.once("destroyed", () => webContents.delete(komaId));
        dialogs.attachPrompt(raw.webContents);
        void raw.webContents.loadURL(url);
        return wrapWebContentsView(raw);
      },
    });

    const ptyTitles = new Map<string, string>();
    const ptyNotifications: Array<{ komaId: string; title: string; body: string }> = [];

    terminalManager = new TerminalManager({
      native: terminalBridge,
      clipboard: { readText: () => Promise.resolve(""), writeText: () => {} },
      openExternal: () => {},
      events: {
        onTitleChanged: (komaId, title) => {
          ptyTitles.set(komaId, title);
        },
        onNotification: (komaId, title, body) => {
          ptyNotifications.push({ komaId, title, body });
          try {
            native.executeDesktopCommand(sid, {
              op: "push-notification",
              komaId: KomaId(komaId),
              label: title || "Terminal",
              target: body,
            });
          } catch {
            // Ignore if session is closing.
          }
        },
        onProgramStatus: (komaId, st) => {
          try {
            native.executeDesktopCommand(sid, {
              op: "apply-program-status",
              komaId: KomaId(komaId),
              statusId: st.id,
              statusState: st.state,
              statusKind: st.kind,
              statusProgress: st.progress,
              statusApp: st.app,
              statusTitle: st.title,
              statusMessage: st.message,
            });
          } catch {
            // Ignore if session is closing.
          }
        },
      },
    });

    coordinator = new DesktopLifecycleCoordinator({
      sessionId: sid,
      native,
      views,
      initialConfig: started.config,
      onFocusWindow: () => {},
    });

    let privateLaunches = 0;
    const sentCommands: { id: string; command: string }[] = [];
    const handler = createDesktopIpcHandler({
      mainWebContents: ui,
      activeStrip: () => stack.active.strip.webContents,
      onOverlay: (state) => stack.setOverlay(state),
      expectedUiUrl: overlayUiUrl(),
      expectedStripUrl: stripUiUrl(),
      native: {
        ...native,
        openDesktopWorkspace(sessionId, action, raw) {
          if (action !== "open-private-workspace")
            return native.openDesktopWorkspace(sessionId, action, raw);
          assert.equal(sessionId, sid);
          assert.equal(raw, undefined);
          privateLaunches++;
          return Promise.resolve();
        },
      },
      sessionId: sid,
      executeCommand: function runCmd(req: DesktopCommandRequest): DesktopCommandResult {
        if (req.op === "install-koma-skill") {
          const result = runCmd({ op: "create-koma", kind: "terminal", focus: true });
          const id = result.terminalLaunches[0]?.komaId;
          if (id) sentCommands.push({ id, command: INSTALL_KOMA_SKILL_COMMAND });
          return result;
        }
        if (isHostAction(req)) {
          return { snapshot: native.getDesktopWorkspace(sid), terminalLaunches: [] };
        }
        const result = native.executeDesktopCommand(sid, toNativeCommandRequest(req));
        for (const launch of result.terminalLaunches) {
          if (!terminalManager?.getSnapshot(launch.komaId)) {
            terminalManager?.spawnTerminal({
              ...launch,
              cols: 80,
              rows: 24,
              cellPxW: 8,
              cellPxH: 16,
              bounds: defaultBounds,
              shell: process.platform === "win32" ? "cmd.exe" : "/bin/sh",
            });
          }
        }
        stack.update(result.snapshot, defaultBounds);
        syncWebViewsAndTerminals(result.snapshot, views, terminalManager, defaultBounds);
        return result;
      },
    });

    let centerCalls = 0;
    ipcMain.on(DESKTOP_IPC_CHANNEL + ":center", () => {
      centerCalls += 1;
      stack.centerFocused();
    });
    let deferSheetConfirmation: (() => Promise<void>) | undefined;
    ipcMain.handle(
      DESKTOP_IPC_CHANNEL,
      async (event: IpcMainInvokeEvent, op: unknown, ...args: unknown[]) => {
        const result = handler(event, op, ...args);
        if (
          op === "execute-command" &&
          isObjectRecord(args[0]) &&
          args[0].op === "request-close-current-sheet"
        ) {
          await deferSheetConfirmation?.();
        }
        return result;
      },
    );

    pollTimer = setInterval(() => {
      coordinator?.pollOnce();
      terminalManager?.pollAll();
    }, 25);

    step = "load-ui";
    await stack.load();
    stack.update(native.getDesktopWorkspace(sid), defaultBounds);
    await waitUntil(
      async () => (await ui.executeJavaScript("document.body.dataset.ready")) === "true",
      5000,
      "renderer ready",
    );

    step = "palette-profile";
    const other = native.startDesktopSession({
      profile: "qa-blue",
      createProfile: true,
      stateDir: tempRoot,
      configPath: cfgPath,
    });
    const enter = (text: string) =>
      ui.executeJavaScript(`(() => {
        const input = document.querySelector(".palette-input");
        input.value = ${JSON.stringify(text)};
        input.dispatchEvent(new Event("input", { bubbles: true }));
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      })()`);
    const waitForUi = (condition: string) =>
      waitUntil(() => ui.executeJavaScript(condition), 3000, condition);
    const openPrompt = async (title: string) => {
      ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
      await waitForUi('document.querySelector("#palette-overlay.is-open") !== null');
      await enter("> " + title);
      await waitForUi(
        `document.querySelector(".palette-title").textContent === ${JSON.stringify(title)}`,
      );
    };
    try {
      await openPrompt("New Profile");
      await enter("QA-Blue");
      await waitForUi('document.getElementById("toaster").textContent.includes("already exists")');
      await ui.executeJavaScript(
        'window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }))',
      );
      await openPrompt("Switch Profile");
      await enter("BLUE");
      await waitUntil(
        () => native.pollDesktopEvents(other.sessionId).focusWindow,
        3000,
        "activate filtered Profile",
      );
      await waitForUi('!document.querySelector("#palette-overlay.is-open")');
    } finally {
      native.shutdownDesktopSession(other.sessionId);
    }

    step = "palette-private";
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
    await waitForUi('document.querySelector("#palette-overlay.is-open") !== null');
    await enter("> New private workspace");
    await waitForUi('!document.querySelector("#palette-overlay.is-open")');
    assert.equal(privateLaunches, 1);

    // 1. IME composition guard + Esc restores prior Koma Mode input target in real DOM.
    step = "shortcut-ime-and-esc-restore";
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "toggle-input-mode");
    await waitUntil(
      async () => (await ui.executeJavaScript("document.body.dataset.inputTarget")) === "koma-mode",
      3000,
      "koma-mode target",
    );

    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("palette-overlay").classList.contains("is-open")',
          ),
        ),
      3000,
      "palette open",
    );

    // Neither Enter nor the Workspace shortcut should dismiss Palette during composition.
    await ui.executeJavaScript(`(() => {
      const input = document.querySelector(".palette-input");
      input.value = ":gh";
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.dispatchEvent(new CompositionEvent("compositionstart", { data: "ｇ", bubbles: true }));
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", isComposing: true, bubbles: true }));
    })()`);
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
    await new Promise((r) => setTimeout(r, 80));

    assert.equal(
      await ui.executeJavaScript(
        'document.getElementById("palette-overlay").classList.contains("is-open")',
      ),
      true,
      "IME Enter and Workspace shortcut must not close Palette",
    );
    assert.equal(
      await stack.active.strip.webContents.executeJavaScript(
        'document.querySelectorAll(".koma-card").length',
      ),
      0,
      "IME Enter must not execute Palette command",
    );

    await ui.executeJavaScript(`(() => {
      const input = document.querySelector(".palette-input");
      input.dispatchEvent(new CompositionEvent("compositionend", { data: ":gh", bubbles: true }));
      input.dispatchEvent(new CompositionEvent("compositionstart", { data: "あ", bubbles: true }));
      input.dispatchEvent(new FocusEvent("blur"));
      window.dispatchEvent(new FocusEvent("blur"));
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        !(await ui.executeJavaScript(
          'document.getElementById("palette-overlay").classList.contains("is-open")',
        )),
      3000,
      "palette closed by Esc",
    );
    const targetAfterEsc: unknown = await ui.executeJavaScript("document.body.dataset.inputTarget");
    assert.equal(targetAfterEsc, "koma-mode", "Esc must restore prior koma-mode input target");

    step = "sheet-shortcut-and-close";
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "sheet-overlay");
    await waitUntil(
      () => ui.executeJavaScript('document.body.dataset.inputTarget === "overlay"'),
      3000,
      "Sheets open",
    );
    await ui.executeJavaScript(
      'window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }))',
    );
    assert.equal(
      await ui.executeJavaScript("document.body.dataset.inputTarget"),
      "koma-mode",
      "Closing Sheets must restore the prior input target",
    );

    // 2. Real Renderer -> Preload -> IPC -> Rust: Palette (:alias, search, > reload), Drawer, Notifications, Status.
    step = "palette-alias-and-search";
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("palette-overlay").classList.contains("is-open")',
          ),
        ),
      3000,
      "palette reopen",
    );
    await ui.executeJavaScript(`(() => {
      const input = document.querySelector(".palette-input");
      input.value = ":gh";
      input.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'Array.from(document.querySelectorAll(".palette-item")).some((el) => el.textContent.includes("https://github.com"))',
          ),
        ),
      3000,
      "alias candidate rendered",
    );
    await ui.executeJavaScript(`(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        (await stack.active.strip.webContents.executeJavaScript(
          'document.querySelectorAll(".koma-card").length',
        )) === 1,
      3000,
      "k1 created via palette alias",
    );
    assert.equal(await ui.executeJavaScript('document.querySelector(".koma-card") === null'), true);
    const body: unknown = await stack.active.strip.webContents.executeJavaScript(`(()=>{
      const {x,y,width,height}=document.querySelector(".koma-body").getBoundingClientRect();
      return {x,y,width,height,dpiScale:1};
    })()`);
    const k1Id: unknown = await stack.active.strip.webContents.executeJavaScript(
      'document.querySelector(".koma-card").dataset.komaId',
    );
    assert.ok(typeof k1Id === "string");
    assert.deepEqual(
      stack.active.contentBoundsByKomaId.get(KomaId(k1Id)),
      body,
      "native Web bounds must match the visible card body",
    );
    assert.equal(await ui.executeJavaScript("document.body.dataset.inputTarget"), "koma-content");

    const openPalette = () => {
      ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
    };

    // Create k2 via search query in Palette.
    openPalette();
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("palette-overlay").classList.contains("is-open")',
          ),
        ),
      3000,
      "palette open for search",
    );
    await ui.executeJavaScript(`(() => {
      const input = document.querySelector(".palette-input");
      input.value = "electron docs";
      input.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'Array.from(document.querySelectorAll(".palette-item")).some((el) => el.textContent.includes("Open: electron docs"))',
          ),
        ),
      3000,
      "search candidate rendered",
    );
    // A long paste must submit the entire input, not the previous candidate.
    const longQuery = "electron docs " + "x".repeat(1024);
    await enter(longQuery);
    await waitUntil(
      async () =>
        (await stack.active.strip.webContents.executeJavaScript(
          'document.querySelectorAll(".koma-card").length',
        )) === 2,
      3000,
      "k2 created via palette search",
    );
    const k2Id: unknown = await stack.active.strip.webContents.executeJavaScript(
      'document.querySelector(".koma-card.is-focused").dataset.komaId',
    );
    assert.ok(typeof k2Id === "string");
    assert.notEqual(k2Id, k1Id);
    const afterSearch = native.getDesktopWorkspace(sid);
    const k2 = afterSearch.sheets[afterSearch.activeSheetIndex]?.komas.find((k) => k.id === k2Id);
    assert.ok(k2?.detail.includes("x".repeat(1024)));

    // > reload config via Palette.
    step = "palette-reload-config";
    writeFileSync(cfgPath, '[layout]\ngap = 24\n[aliases]\ngh = "https://github.com"\n', "utf8");
    openPalette();
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("palette-overlay").classList.contains("is-open")',
          ),
        ),
      3000,
      "palette open for reload",
    );
    await ui.executeJavaScript(`(() => {
      const input = document.querySelector(".palette-input");
      input.value = "> reload";
      input.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'Array.from(document.querySelectorAll(".palette-item")).some((el) => el.textContent.includes("Reload config"))',
          ),
        ),
      3000,
      "reload candidate rendered",
    );
    await ui.executeJavaScript(`(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        (await ui.executeJavaScript(
          'document.querySelector("#toaster .notification-toast span")?.textContent',
        )) === "Config reloaded",
      3000,
      "config reloaded toast",
    );

    // 3. Real PTY + Drawer lifecycle: create terminal via Palette, stow (Koma Mode `a`), verify PTY keeps running, place from Drawer UI.
    step = "pty-drawer-continuity";
    openPalette();
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("palette-overlay").classList.contains("is-open")',
          ),
        ),
      3000,
      "palette open for terminal",
    );
    await ui.executeJavaScript(`(() => {
      const input = document.querySelector(".palette-input");
      input.value = ":terminal";
      input.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'Array.from(document.querySelectorAll(".palette-item")).some((el) => el.textContent.includes("Open: :terminal"))',
          ),
        ),
      3000,
      "terminal candidate rendered",
    );
    await ui.executeJavaScript(`(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    })()`);
    await waitUntil(
      async () =>
        (await stack.active.strip.webContents.executeJavaScript(
          'document.querySelectorAll(".koma-card").length',
        )) === 3,
      3000,
      "terminal koma created",
    );
    const rawTermId: unknown = await stack.active.strip.webContents.executeJavaScript(
      'document.querySelector(".koma-card.is-focused").dataset.komaId',
    );
    assert.ok(typeof rawTermId === "string");
    const termId = KomaId(rawTermId);
    assert.ok(terminalManager.getSnapshot(termId)?.visible, "terminal should start visible");

    // A shell-local variable distinguishes a continuous session from a replacement PTY.
    const windows = process.platform === "win32";
    assert.ok(
      terminalBridge.terminalRunCommand(
        termId,
        windows ? "set DRAWER_TEST=stowed" : "DRAWER_TEST=stowed",
      ),
      "terminal must accept input before stowing",
    );

    const pressKey = (key: string) =>
      ui.executeJavaScript(`window.dispatchEvent(new KeyboardEvent("keydown", {
        key: ${JSON.stringify(key)}, bubbles: true
      }))`);
    await waitForUi('!document.querySelector("#palette-overlay.is-open")');
    // Stow focused terminal via Koma Mode `a` (through Rust-supplied komaShortcuts -> IPC -> syncWebViewsAndTerminals).
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "toggle-input-mode");
    await waitForUi('document.body.dataset.inputMode === "koma-mode"');
    await pressKey("a");
    await waitUntil(
      async () =>
        (await ui.executeJavaScript(
          "(async () => (await window.komaDesktop.getWorkspace()).drawer.length)()",
        )) === 1,
      3000,
      "terminal stowed to drawer",
    );
    assert.equal(
      terminalManager.getSnapshot(termId)?.visible,
      false,
      "syncWebViewsAndTerminals must hide terminal overlay without closing PTY",
    );

    assert.ok(
      terminalBridge.terminalRunCommand(
        termId,
        windows ? "echo %DRAWER_TEST%-alive" : "echo $DRAWER_TEST-alive",
      ),
      "stowed terminal must accept input",
    );
    await waitUntil(
      () => terminalBridge.terminalSnapshotText(termId).includes("stowed-alive"),
      3000,
      () =>
        `output from the original stowed shell (exited=${terminalManager?.getSnapshot(termId)?.exited})`,
    );

    step = "pty-drawer-title";
    ptyTitles.delete(termId);
    assert.ok(
      terminalBridge.terminalRunCommand(
        termId,
        windows
          ? "title stowed-pty-alive"
          : "printf '\\033]0;stowed-pty-alive\\007\\033]9;stowed-note\\007'",
      ),
      "stowed terminal must accept the title command",
    );
    await waitUntil(
      () => {
        const title = ptyTitles.get(termId);
        // ConPTY can decorate the title set by cmd; the POSIX command emits the exact OSC payload.
        return windows ? !!title?.includes("stowed-pty-alive") : title === "stowed-pty-alive";
      },
      3000,
      () => `stowed PTY title (event=${ptyTitles.has(termId)})`,
    );
    if (!windows) {
      step = "pty-drawer-notification";
      await waitUntil(
        () =>
          ptyNotifications.some(
            (n) =>
              n.komaId === termId &&
              (n.title.includes("stowed-note") || n.body.includes("stowed-note")),
          ),
        3000,
        "OSC 9 notification from stowed PTY",
      );
    }

    step = "pty-drawer-restore";
    await pressKey("Tab");
    await waitForUi('!!document.querySelector("#drawer-overlay.is-open .is-selected")');
    await pressKey("x");
    await waitForUi('!!document.querySelector("#drawer-overlay .list-overlay-empty")');
    await pressKey("u");
    await waitForUi('!!document.querySelector("#drawer-overlay .is-selected")');
    await pressKey("Tab");
    await waitForUi('!document.querySelector("#drawer-overlay.is-open")');
    await pressKey("Tab");
    await waitForUi('!!document.querySelector("#drawer-overlay.is-open")');
    await ui.executeJavaScript(`(() => {
      document.querySelector('#drawer-overlay .list-overlay-row-main').click();
    })()`);
    await waitUntil(
      async () =>
        (await ui.executeJavaScript(
          "(async () => (await window.komaDesktop.getWorkspace()).drawer.length)()",
        )) === 0,
      3000,
      "terminal placed from drawer UI",
    );
    assert.equal(
      terminalManager.getSnapshot(termId)?.visible,
      true,
      "placed terminal must reconnect and become visible",
    );

    // 4. Notifications (unread/read, focus source) & Status & Closed-Koma non-misdirection through Renderer UI.
    step = "notifications-status-and-closed-guard";
    await ui.executeJavaScript(`(async () => {
      await window.komaDesktop.executeCommand({
        op: "apply-program-status",
        komaId: ${JSON.stringify(k1Id)},
        statusId: "build",
        statusState: "working",
        statusProgress: 65,
        statusApp: "cargo",
        statusTitle: "Building",
        statusMessage: "koma-desktop"
      });
      await window.komaDesktop.executeCommand({
        op: "push-notification",
        komaId: ${JSON.stringify(k1Id)},
        label: "CI",
        target: "Passed"
      });
      await window.komaDesktop.executeCommand({
        op: "push-notification", komaId: ${JSON.stringify(k2Id)}, label: "Other", target: "Ready"
      });
      await window.komaDesktop.executeCommand({ op: "focus-koma", komaId: ${JSON.stringify(k2Id)} });
    })()`);

    // Open Notifications UI and click the k1 notification -> must focus k1 and mark read.
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "notifications");
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("notifications-overlay").classList.contains("is-open") && document.getElementById("notifications-overlay").textContent.includes("CI — Passed")',
          ),
        ),
      3000,
      "notifications overlay open with CI notification",
    );
    await ui.executeJavaScript(
      'document.querySelector("#notifications-overlay .list-overlay-items").style.height = "60px"',
    );
    await pressKey("j");
    await waitForUi(`(() => {
      const list = document.querySelector("#notifications-overlay .list-overlay-items");
      const row = list.querySelector(".is-selected");
      return row === list.children[1] && list.scrollTop > 0 &&
        row.getBoundingClientRect().bottom <= list.getBoundingClientRect().bottom + 1;
    })()`);
    await pressKey("k");
    await waitForUi('!!document.querySelector("#notifications-overlay .is-selected:first-child")');
    await pressKey("m");
    await waitForUi('!document.querySelector("#notifications-overlay.is-open")');
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "notifications");
    await waitForUi('!!document.querySelector("#notifications-overlay.is-open")');
    await ui.executeJavaScript(`(() => {
      const rows = Array.from(document.querySelectorAll('#notifications-overlay .list-overlay-row-main'));
      const ci = rows.find((r) => r.textContent.includes("CI — Passed"));
      ci.click();
    })()`);
    await waitUntil(
      async () =>
        (await stack.active.strip.webContents.executeJavaScript(
          'document.querySelector(".koma-card.is-focused")?.dataset.komaId',
        )) === k1Id,
      3000,
      "notification focused k1",
    );

    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "status");
    await waitForUi(`!!document.querySelector('#status-overlay.is-open .status-dot[data-state="working"]') &&
      document.querySelector("#status-overlay .status-state").textContent === "working 65%" &&
      document.querySelector("#status-overlay").textContent.includes("koma-desktop")`);
    await pressKey("g");
    await waitForUi('!document.querySelector("#status-overlay.is-open")');

    // Close k1, focus k2, then click the old k1 notification -> must show error toast and stay focused on k2.
    await ui.executeJavaScript(`(async () => {
      await window.komaDesktop.executeCommand({ op: "close-koma", komaId: ${JSON.stringify(k1Id)} });
      await window.komaDesktop.executeCommand({ op: "focus-koma", komaId: ${JSON.stringify(k2Id)} });
    })()`);
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "notifications");
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("notifications-overlay").textContent.includes("[Closed]")',
          ),
        ),
      3000,
      "closed notification marked [Closed]",
    );
    await ui.executeJavaScript(`(() => {
      const rows = Array.from(document.querySelectorAll('#notifications-overlay .list-overlay-row-main'));
      const ci = rows.find((r) => r.textContent.includes("CI — Passed"));
      ci.click();
    })()`);
    await waitUntil(
      async () =>
        Boolean(
          await ui.executeJavaScript(
            'document.getElementById("toaster").textContent.includes("no longer exists")',
          ),
        ),
      3000,
      "closed koma error toast",
    );
    const focusedAfterClosedClick: unknown = await stack.active.strip.webContents.executeJavaScript(
      'document.querySelector(".koma-card.is-focused")?.dataset.komaId',
    );
    assert.equal(
      focusedAfterClosedClick,
      k2Id,
      "clicking notification of closed koma must not misdirect focus away from k2",
    );

    step = "palette-install-koma-skill";
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
    await waitForUi('document.querySelector("#palette-overlay.is-open") !== null');
    await enter("> Install Koma skill");
    await waitForUi('!document.querySelector("#palette-overlay.is-open")');
    const afterInstall = native.getDesktopWorkspace(sid);
    const installerId = afterInstall.sheets[afterInstall.activeSheetIndex]?.focusedKomaId;
    assert.ok(
      installerId && installerId !== k2Id && terminalManager.getSnapshot(installerId)?.visible,
    );
    assert.deepEqual(sentCommands, [
      {
        id: installerId,
        command: "npx --yes skills@latest add nekonata-team/koma --skill koma --global",
      },
    ]);

    step = "sheet-close-confirmation";
    const command = (request: DesktopCommandRequest) =>
      ui.executeJavaScript(`window.komaDesktop.executeCommand(${JSON.stringify(request)})`);
    const snapshot = () => native.getDesktopWorkspace(sid);
    const existingSheetIds = snapshot().sheets.map((s) => s.id);
    async function openWebSheet() {
      await command({ op: "add-named-sheet", label: "Modal regression", focus: true });
      await command({ op: "create-koma", kind: "web", target: "about:blank", focus: true });
      const { sheets, activeSheetIndex } = snapshot();
      const sheet = sheets[activeSheetIndex];
      const komaId = sheet?.focusedKomaId;
      assert.ok(sheet && komaId);
      views.createView(komaId, "about:blank", defaultBounds);
      const page = webContents.get(komaId);
      assert.ok(page);
      return { sheetId: sheet.id, komaId, page };
    }
    const verifyIntact = ({ sheetId, komaId }: Awaited<ReturnType<typeof openWebSheet>>) => {
      const { sheets } = snapshot();
      assert.deepEqual(
        sheets.map((s) => s.id),
        [...existingSheetIds, sheetId],
      );
      assert.deepEqual(
        sheets.at(-1)?.komas.map((k) => k.id),
        [komaId],
      );
    };
    const waitForSheetClosed = () =>
      waitUntil(
        () => snapshot().sheets.length === existingSheetIds.length,
        3000,
        "confirmed Sheet closed",
      );
    const requestCloseSheet = () =>
      ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "request-close-current-sheet");
    const activeDialogs = `Array.from(document.querySelectorAll('[role="dialog"][aria-modal="true"]'))
      .filter((dialog) => dialog.checkVisibility({ visibilityProperty: true }) && !dialog.closest("[inert]"))`;
    const waitForDialog = (title: string, focusedButton?: string) =>
      waitForUi(`(() => {
        const dialogs = ${activeDialogs};
        return dialogs.length === 1 && dialogs[0].contains(document.activeElement) &&
          dialogs[0].textContent.includes(${JSON.stringify(title)}) &&
          (${focusedButton === undefined} ||
            document.activeElement.textContent.trim() === ${JSON.stringify(focusedButton)});
      })()`);
    const waitForNoDialog = () => waitForUi(`(${activeDialogs}).length === 0`);
    const chooseCloseSheet = (action: "focus" | "click") =>
      ui.executeJavaScript(`Array.from(document.querySelectorAll(".koma-confirm-actions button"))
        .find((button) => button.textContent.trim() === "Close Sheet").${action}()`);
    const sendDialogKey = async (key: "Enter" | " " | "Escape") => {
      const code = key === " " ? "Space" : key;
      const windowsVirtualKeyCode = key === "Enter" ? 13 : key === "Escape" ? 27 : 32;
      const params = { key, code, windowsVirtualKeyCode };
      await ui.debugger.sendCommand("Input.dispatchKeyEvent", { ...params, type: "rawKeyDown" });
      if (key !== "Escape") {
        await ui.debugger.sendCommand("Input.dispatchKeyEvent", {
          ...params,
          type: "char",
          text: key === "Enter" ? "\r" : " ",
        });
      }
      await ui.debugger.sendCommand("Input.dispatchKeyEvent", { ...params, type: "keyUp" });
    };

    ui.debugger.attach("1.3");
    const first = await openWebSheet();
    /* oxlint-disable no-await-in-loop */
    for (const key of ["Enter", " ", "Escape"] as const) {
      requestCloseSheet();
      await waitForDialog("Close sheet", "Cancel");
      await sendDialogKey(key);
      await waitForNoDialog();
      verifyIntact(first);
    }
    /* oxlint-enable no-await-in-loop */

    requestCloseSheet();
    await waitForDialog("Close sheet", "Cancel");
    await chooseCloseSheet("focus");
    await ui.executeJavaScript(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown", {
      key: "Enter", isComposing: true, bubbles: true, cancelable: true
    }))`);
    await waitForDialog("Close sheet", "Close Sheet");
    verifyIntact(first);

    step = "web-confirm-preempts-sheet";
    const accepted = first.page.executeJavaScript('confirm("Web confirmation")');
    await waitForDialog("Web confirmation", "OK");
    await sendDialogKey("Enter");
    assert.equal(await accepted, true);
    await waitForDialog("Close sheet", "Close Sheet");
    verifyIntact(first);
    await sendDialogKey("Enter");
    await waitForSheetClosed();

    step = "web-confirm-before-sheet-result";
    const second = await openWebSheet();
    let releaseSheetConfirmation: (() => void) | undefined;
    const delayed = new Promise<void>((resolve) => {
      releaseSheetConfirmation = resolve;
    });
    let confirmationReceived = false;
    deferSheetConfirmation = () => {
      confirmationReceived = true;
      return delayed;
    };
    requestCloseSheet();
    await waitUntil(() => confirmationReceived, 3000, "Sheet confirmation IPC held");
    const declined = second.page.executeJavaScript('confirm("Web confirmation first")');
    await waitForDialog("Web confirmation first", "OK");
    deferSheetConfirmation = undefined;
    assert.ok(releaseSheetConfirmation);
    releaseSheetConfirmation();
    await waitForDialog("Web confirmation first", "OK");
    await sendDialogKey("Escape");
    assert.equal(await declined, false);
    await waitForDialog("Close sheet", "Cancel");
    verifyIntact(second);

    step = "discard-destroyed-web-dialog-only";
    // No parent owns this view. Keep it alive until we explicitly close its WebContents.
    const detached = createIsolatedWebView(started.webPartition);
    dialogs.attachPrompt(detached.webContents);
    await detached.webContents.loadURL("about:blank");
    const detachedConfirm = detached.webContents
      .executeJavaScript('confirm("Detached page")')
      .catch(() => {});
    await waitForDialog("Detached page", "OK");
    const permission = dialogs.requestDialog(
      { kind: "permission", origin: "https://example.test", message: "Site permission" },
      [second.page],
    );
    detached.webContents.close();
    await waitForDialog("Site permission", "Deny");
    await sendDialogKey("Escape");
    assert.equal(await permission, false);
    await detachedConfirm;
    await waitForDialog("Close sheet", "Cancel");
    verifyIntact(second);

    step = "auth-and-screen-share-overlap";
    const responses: number[] = [];
    for (const channel of ["auth-response", "display-media-response"]) {
      ipcMain.handle(`${DESKTOP_IPC_CHANNEL}:${channel}`, (_event, id: number, result: unknown) => {
        assert.equal(result, null);
        responses.push(id);
      });
    }
    ui.send(`${DESKTOP_IPC_CHANNEL}:display-media-prompt`, {
      requestId: 3,
      origin: "https://example.test",
      audioRequested: false,
      sources: [{ id: "screen:0", name: "Screen", kind: "screen" }],
    });
    await waitForDialog("Share your screen");
    for (const requestId of [1, 2]) {
      ui.send(`${DESKTOP_IPC_CHANNEL}:auth-prompt`, {
        requestId,
        host: `user-${requestId}.example.test`,
        port: 443,
        realm: "",
        isProxy: false,
      });
    }
    await waitForDialog("user-1.example.test");
    ui.send(`${DESKTOP_IPC_CHANNEL}:auth-prompt-cancelled`, 1);
    await waitForDialog("user-2.example.test");
    await sendDialogKey("Escape");
    await waitForDialog("Share your screen");
    await sendDialogKey("Escape");
    await waitForDialog("Close sheet", "Cancel");
    await waitUntil(() => responses.length >= 2, 3000, "screen share and remaining auth cancelled");
    assert.deepEqual(responses, [2, 3]);
    verifyIntact(second);

    step = "sheet-close-by-click";
    await chooseCloseSheet("click");
    await waitForSheetClosed();
    ui.debugger.detach();

    step = "width-mode-actions";
    const focusedKoma = () => {
      const current = snapshot();
      const activeSheet = current.sheets[current.activeSheetIndex];
      return activeSheet?.komas.find((k) => k.id === activeSheet.focusedKomaId);
    };
    // Enter Width Mode via Koma Mode `w`, verifying single Rust SoT + toast z-order + keys.
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "toggle-input-mode");
    await waitForUi('document.body.dataset.inputMode === "koma-mode"');
    await pressKey("w");
    await waitForUi(
      'document.body.dataset.inputMode === "width-mode" && document.getElementById("toaster").textContent.includes("Width Mode")',
    );
    assert.equal(snapshot().mode, "width-mode");
    assert.equal(
      win.contentView.children.at(-1),
      stack.overlay,
      "toast should raise overlay without detaching it",
    );
    await pressKey("f");
    await waitUntil(() => focusedKoma()?.maximized === true, 3000, "width-mode f maximizes");
    await pressKey("f");
    await waitUntil(() => focusedKoma()?.maximized === false, 3000, "width-mode f restores");
    const centersBefore = centerCalls;
    await pressKey("c");
    await waitUntil(() => centerCalls === centersBefore + 1, 3000, "width-mode c centers");
    await pressKey("1");
    await waitForUi('document.body.dataset.inputMode === "content-input"');
    assert.equal(snapshot().mode, "content-input");
    assert.equal(focusedKoma()?.widthKind, "proportional");

    // Esc exits Width Mode back to content-input.
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "toggle-input-mode");
    await waitForUi('document.body.dataset.inputMode === "koma-mode"');
    await pressKey("w");
    await waitForUi('document.body.dataset.inputMode === "width-mode"');
    await pressKey("Escape");
    await waitForUi('document.body.dataset.inputMode === "content-input"');
    assert.equal(snapshot().mode, "content-input");

    // toggle-input-mode (Ctrl+,) exits Width Mode back to content-input.
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "toggle-input-mode");
    await waitForUi('document.body.dataset.inputMode === "koma-mode"');
    await pressKey("w");
    await waitForUi('document.body.dataset.inputMode === "width-mode"');
    ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "toggle-input-mode");
    await waitForUi('document.body.dataset.inputMode === "content-input"');
    assert.equal(snapshot().mode, "content-input");

    step = "background-insert";
    const sheet = afterInstall.sheets[afterInstall.activeSheetIndex];
    const focused = sheet?.komas.find((k) => k.id === installerId);
    assert.ok(sheet && focused);
    const bounds = { ...defaultBounds, width: 800 };
    const original = { ...focused, widthKind: "fixed" as const, widthValue: 640 };
    const update = (komas: typeof sheet.komas) =>
      stack.update({ ...afterInstall, activeSheetIndex: 0, sheets: [{ ...sheet, komas }] }, bounds);
    update([original]);
    const screenX = () => {
      const frame = stack.active.contentBoundsByKomaId.get(installerId);
      assert.ok(frame);
      return frame.x + stack.active.group.getBounds().x;
    };
    const before = screenX();
    const inserted = { ...original, id: KomaId("inserted") };
    update([inserted, original]);
    assert.equal(screenX(), before);
    update([inserted, original]);
    assert.equal(screenX(), before);
    update([inserted, { ...original, id: KomaId("second"), widthValue: 420 }, original]);
    assert.equal(screenX(), before);

    win.close();
  } catch (err) {
    const message = err instanceof Error ? (err.stack ?? err.message) : String(err);
    throw new Error(`Overlay Electron runner failed at step [${step}]: ${message}`, { cause: err });
  } finally {
    if (pollTimer !== null) {
      clearInterval(pollTimer);
    }
    terminalManager?.disposeAll();
    coordinator?.shutdown();
    try {
      rmSync(tempRoot, { recursive: true, force: true });
    } catch (err) {
      if (
        process.platform !== "win32" ||
        !(err instanceof Error) ||
        !("code" in err) ||
        err.code !== "EPERM"
      ) {
        cleanupError = err;
      }
    }
    app.quit();
  }
  if (cleanupError !== undefined) {
    throw cleanupError;
  }
}

void app.whenReady().then(() =>
  run().catch((err) => {
    console.error(err);
    app.exit(1);
  }),
);
