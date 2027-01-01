import { assertTerminalContract } from "../src/platform/native.js";
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  TerminalManager,
  isSafeExternalLink,
} from "../src/features/terminal/terminal-manager.main.js";
import {
  resolveTerminalImeRect,
  resolveTerminalTypography,
} from "../src/features/terminal/terminal-surface.ui.js";
import { validateIpcRequest } from "../src/platform/ipc-validators.js";
import {
  KomaId,
  type NativeTerminalBridge,
  type TerminalMouseInput,
  type TerminalPollResult,
  type TerminalSpawnOptions,
} from "../src/shared/contract.js";

const term1 = KomaId("term-1");
const term2 = KomaId("term-2");
const termSession = KomaId("term-session");
const termOneshot = KomaId("term-oneshot");
const termA = KomaId("term-a");
const termB = KomaId("term-b");
const termRc = KomaId("term-rc");

function createFakeTerminalBridge() {
  const spawned: TerminalSpawnOptions[] = [];
  const resizes: Array<{
    komaId: string;
    cols: number;
    rows: number;
    cellPxW: number;
    cellPxH: number;
  }> = [];
  const closed: string[] = [];
  const keyCalls: Array<{ komaId: string; code: string; action: string }> = [];
  const writes: Array<{ komaId: string; text: string }> = [];
  const pasted: Array<{ komaId: string; text: string }> = [];
  const pollResults = new Map<string, TerminalPollResult>();
  const links = new Map<string, string>();
  const zooms = new Map<string, number>();
  const reloadedDark: boolean[] = [];
  let extendedSelections = 0;

  const bridge: NativeTerminalBridge = {
    terminalSpawn(options) {
      spawned.push(options);
      zooms.set(options.komaId, 1.0);
    },
    terminalUpdateOverlay() {},
    terminalResize(komaId, cols, rows, cellPxW, cellPxH) {
      resizes.push({ komaId, cols, rows, cellPxW, cellPxH });
    },
    terminalSendKey(komaId, code, _mods, action) {
      keyCalls.push({ komaId, code, action });
      return true;
    },
    terminalWriteInput(komaId, text) {
      writes.push({ komaId, text });
      return true;
    },
    terminalBeginSelection() {
      return true;
    },
    terminalExtendSelection() {
      extendedSelections += 1;
      return true;
    },
    terminalSelectAll() {
      return true;
    },
    terminalClearSelection() {
      return true;
    },
    terminalClearScreen() {
      return true;
    },
    terminalCopySelection(komaId) {
      return `selected:${komaId}`;
    },
    terminalPaste(komaId, text) {
      pasted.push({ komaId, text });
      return true;
    },
    terminalScroll() {},
    terminalScrollToBottom() {},
    terminalLinkAt(komaId, col, row) {
      return links.get(`${komaId}:${col}:${row}`) ?? null;
    },
    terminalAdjustZoom(komaId, step, defaultZoom) {
      const current = zooms.get(komaId) ?? 1.0;
      const next = step === 0 ? defaultZoom : Math.min(2.0, Math.max(0.5, current + step * 0.1));
      zooms.set(komaId, next);
      return next;
    },
    terminalPinchZoom(komaId, scale) {
      const current = zooms.get(komaId) ?? 1.0;
      const next = Math.min(2.0, Math.max(0.5, current * scale));
      zooms.set(komaId, next);
      return next;
    },
    terminalSendMouse() {
      return true;
    },
    terminalPoll(komaId) {
      return (
        pollResults.get(komaId) ?? {
          exited: false,
          bell: false,
          promptStarted: false,
          notifications: [],
          programStatuses: [],
        }
      );
    },
    terminalClose(komaId) {
      closed.push(komaId);
      return true;
    },
    terminalReloadSettings(dark) {
      reloadedDark.push(dark);
    },
    terminalSnapshotText: () => "",
    terminalRunCommand: () => true,
    terminalPressChord: () => true,
    terminalSignalForeground: () => true,
    terminalCaptureFrame: () => ({
      cols: 80,
      rows: 24,
      background: "#1a1b26ff",
      backgrounds: [],
      glyphs: [],
      decorations: [],
      images: [],
      imagePlacements: [],
      zoomFactor: 1,
      kittyReportAll: false,
    }),
    terminalResolveRestoreCommand(command, sessionPrefixes) {
      if (!command) return null;
      for (const prefix of sessionPrefixes) {
        if (
          prefix &&
          command.startsWith(prefix) &&
          command.slice(prefix.length).trim().length > 0
        ) {
          return command;
        }
      }
      return null;
    },
  };

  return {
    bridge,
    spawned,
    resizes,
    closed,
    keyCalls,
    writes,
    pasted,
    pollResults,
    links,
    reloadedDark,
    getExtendedSelections: () => extendedSelections,
  };
}

void describe("TerminalManager and NativeTerminalBridge contract", () => {
  void it("verifies NativeTerminalBridge contract", () => {
    const fake = createFakeTerminalBridge();
    const checked = assertTerminalContract(fake.bridge);
    assert.equal(checked.terminalPoll("id").exited, false);
    assert.throws(
      () =>
        Reflect.apply(checked.terminalSendMouse.bind(checked), undefined, [
          "id",
          { action: "bad" },
        ]),
      /arguments for terminalSendMouse/,
    );
    assert.throws(() => checked.terminalScroll("id", NaN), /arguments for terminalScroll/);
    assert.throws(() => checked.terminalScroll("id", 1, Infinity), /arguments for terminalScroll/);
    const prefixes = ["session"];
    prefixes.length = 2;
    assert.throws(
      () => checked.terminalResolveRestoreCommand("cmd", prefixes),
      /arguments for terminalResolveRestoreCommand/,
    );
    assert.throws(() => assertTerminalContract({}), /missing required terminal export/);
  });

  void it("requires binary RGBA data inside terminal frames", () => {
    const { bridge } = createFakeTerminalBridge();
    const poll = (rgba: unknown) =>
      assertTerminalContract({
        ...bridge,
        terminalPoll: () => ({
          ...bridge.terminalPoll("id"),
          frame: {
            cols: 80,
            rows: 24,
            background: "#000000",
            backgrounds: [],
            glyphs: [],
            decorations: [],
            images: [{ key: "pixel", width: 1, height: 1, rgba }],
            imagePlacements: [],
            zoomFactor: 1,
            kittyReportAll: false,
          },
        }),
      }).terminalPoll("id", true);
    const bytes = new Uint8Array([0, 0, 0, 255]);
    assert.equal(poll(bytes).frame?.images[0]?.rgba, bytes);
    assert.throws(() => poll([...bytes]), /result from terminalPoll/);
  });

  void it("reconnects only permitted sessions on restore and skips single-shot commands", () => {
    const fake = createFakeTerminalBridge();
    const manager = new TerminalManager({
      native: fake.bridge,
      clipboard: { readText: () => Promise.resolve(""), writeText: () => {} },
      openExternal: () => {},
    });

    const bounds = { x: 0, y: 0, width: 800, height: 600, dpiScale: 2.0 };
    manager.spawnTerminal({
      komaId: termSession,
      cols: 80,
      rows: 24,
      cellPxW: 16,
      cellPxH: 32,
      bounds,
      command: "tmux attach -t work",
      restored: true,
      sessionPrefixes: ["tmux "],
    });
    manager.spawnTerminal({
      komaId: termOneshot,
      cols: 80,
      rows: 24,
      cellPxW: 16,
      cellPxH: 32,
      bounds,
      command: "cargo test",
      restored: true,
      sessionPrefixes: ["tmux "],
    });

    assert.equal(fake.spawned[0]?.command, "tmux attach -t work");
    assert.equal(fake.spawned[1]?.command, undefined);
    assert.equal(manager.disposeAll(), 2);
  });

  void it("routes text input, key repeat, clipboard, links, zoom, OSC 7 cwd, and exit strictly by KomaId", async () => {
    const fake = createFakeTerminalBridge();
    let clipText = "clipboard-payload";
    const openedUrls: string[] = [];
    const cwdUpdates: Array<{ komaId: string; cwd: string }> = [];
    const exitedIds: string[] = [];
    const promptStartedIds: string[] = [];
    const promptSubmittedIds: string[] = [];

    const manager = new TerminalManager({
      native: fake.bridge,
      clipboard: {
        readText: () => Promise.resolve(clipText),
        writeText: (text) => {
          clipText = text;
        },
      },
      openExternal: (url) => {
        openedUrls.push(url);
      },
      events: {
        onPwdChanged: (komaId, cwd) => cwdUpdates.push({ komaId, cwd }),
        onExited: (komaId) => exitedIds.push(komaId),
        onPromptStarted: (komaId) => promptStartedIds.push(komaId),
        onPromptSubmitted: (komaId) => promptSubmittedIds.push(komaId),
      },
    });

    const bounds = { x: 0, y: 0, width: 800, height: 600, dpiScale: 1.0 };
    manager.spawnTerminal({
      komaId: term1,
      cols: 80,
      rows: 24,
      cellPxW: 10,
      cellPxH: 20,
      bounds,
    });
    manager.spawnTerminal({
      komaId: term2,
      cols: 80,
      rows: 24,
      cellPxW: 10,
      cellPxH: 20,
      bounds,
    });

    manager.writeInput(term1, "漢字");
    manager.sendKey(
      term2,
      "KeyA",
      { shift: false, control: false, alt: false, logo: false },
      "repeat",
    );
    assert.deepEqual(fake.writes, [{ komaId: "term-1", text: "漢字" }]);
    assert.deepEqual(fake.keyCalls, [{ komaId: "term-2", code: "KeyA", action: "repeat" }]);

    manager.updateOverlay(term1, bounds, { visible: true, focused: true, zOrder: 1 });
    await manager.surfaceAction(term1, { kind: "paste" });
    const pendingPaste = manager.surfaceAction(term1, { kind: "paste" });
    manager.updateOverlay(term1, bounds, { visible: true, focused: false, zOrder: 0 });
    await pendingPaste;
    assert.deepEqual(fake.pasted, [{ komaId: "term-1", text: "clipboard-payload" }]);
    const win = process.platform === "win32";
    const path = win ? "C:\\A B\\it's.txt" : "/tmp/A B/it's.txt";
    await manager.surfaceAction(term2, { kind: "drop-file", path: "relative" });
    assert.equal(fake.pasted.length, 1);
    await manager.surfaceAction(term2, { kind: "drop-file", path });
    assert.deepEqual(fake.pasted[1], {
      komaId: "term-2",
      text: win ? `"${path}" ` : "'/tmp/A B/it'\\''s.txt' ",
    });
    assert.throws(
      () =>
        validateIpcRequest("terminal-surface", [
          "term-2",
          { kind: "drop-file", path: path + "\n" },
        ]),
      /Invalid dropped/,
    );
    const pointerAction = (clientX: number, clientY: number) => ({
      kind: "mouse" as const,
      taps: 1,
      clientX,
      clientY,
      input: {
        action: "press" as const,
        button: "right" as const,
        anyButtonPressed: true,
        x: 41,
        y: 42,
        widthPx: bounds.width,
        heightPx: bounds.height,
        cellWidthPx: 10,
        cellHeightPx: 20,
        mods: { shift: false, alt: false, logo: false, control: false },
      },
    });
    assert.doesNotThrow(() =>
      validateIpcRequest("terminal-surface", ["term-2", pointerAction(-12, -3)]),
    );
    assert.throws(
      () => validateIpcRequest("terminal-surface", ["term-2", pointerAction(Number.NaN, 0)]),
      /Invalid terminal pointer input/,
    );
    assert.throws(
      () =>
        validateIpcRequest("terminal-surface", [
          "term-2",
          pointerAction(0, Number.POSITIVE_INFINITY),
        ]),
      /Invalid terminal pointer input/,
    );
    assert.equal(manager.copySelection(term2), "selected:term-2");
    assert.equal(clipText, "selected:term-2");

    fake.links.set("term-1:4:2", "https://example.com");
    fake.links.set("term-2:4:2", "javascript:alert(1)");
    const mouse = (action: TerminalMouseInput["action"], modifier = false, id: KomaId = term1) =>
      manager.surfaceAction(id, {
        kind: "mouse",
        taps: 2,
        input: {
          action,
          button: action === "motion" ? undefined : "left",
          anyButtonPressed: action === "press",
          x: 41,
          y: 42,
          widthPx: bounds.width,
          heightPx: bounds.height,
          cellWidthPx: 10,
          cellHeightPx: 20,
          mods: { shift: false, alt: false, logo: modifier, control: modifier },
        },
      });
    fake.bridge.terminalSendMouse = () => false;
    await mouse("press");
    await mouse("release");
    manager.copyOnSelect = true;
    assert.equal(await mouse("motion"), undefined);
    assert.equal(await mouse("motion", true, term2), undefined);
    assert.equal(await mouse("motion", true), "pointer");
    assert.equal(openedUrls.length, 0);
    await mouse("press", true);
    await mouse("release", true);
    fake.bridge.terminalSendMouse = () => true;
    await mouse("press");
    await mouse("release");
    assert.equal(clipText, "selected:term-2");
    fake.bridge.terminalSendMouse = () => false;
    await mouse("press");
    assert.equal(clipText, "selected:term-2");
    await mouse("release");
    assert.equal(clipText, "selected:term-1");
    assert.deepEqual(openedUrls, ["https://example.com"]);
    assert.equal(isSafeExternalLink("https://example.com"), true);
    assert.equal(isSafeExternalLink("javascript:alert(1)"), false);

    assert.ok(Math.abs(manager.adjustZoom(term1, 2) - 1.2) < 1e-6);
    assert.ok(Math.abs(manager.pinchZoom(term1, 1.25) - 1.5) < 1e-6);
    await manager.surfaceAction(term1, { kind: "pinch-zoom", scale: 0.5 });
    assert.ok(Math.abs((manager.getSnapshot(term1)?.zoomFactor ?? 0) - 0.75) < 1e-6);
    assert.equal(manager.getSnapshot(term2)?.zoomFactor, 1.0);

    manager.updateOverlay(term1, bounds, { visible: true, focused: true, zOrder: 1 });
    await manager.surfaceAction(term1, {
      kind: "key",
      code: "Enter",
      mods: { shift: false, control: false, alt: false, logo: false },
      action: "press",
    });
    assert.deepEqual(promptSubmittedIds, ["term-1"]);

    await mouse("press");
    const beforeScrollExtend = fake.getExtendedSelections();
    await manager.surfaceAction(term1, { kind: "scroll", lines: -3, x: 40, y: 40 });
    assert.equal(fake.getExtendedSelections(), beforeScrollExtend + 1);
    await mouse("release");

    manager.reloadSettings(false);
    assert.deepEqual(fake.reloadedDark, [false]);
    assert.equal(manager.defaultDark, false);

    fake.pollResults.set("term-1", {
      exited: false,
      bell: false,
      promptStarted: true,
      pwdChanged: "/tmp/project",
      notifications: [],
      programStatuses: [],
    });
    fake.pollResults.set("term-2", {
      exited: true,
      bell: false,
      promptStarted: false,
      pwdChanged: "relative/ignored",
      notifications: [],
      programStatuses: [],
    });
    manager.pollAll();
    assert.deepEqual(promptStartedIds, ["term-1"]);
    assert.deepEqual(cwdUpdates, [{ komaId: "term-1", cwd: "/tmp/project" }]);
    assert.deepEqual(exitedIds, ["term-2"]);
    assert.equal(manager.getSnapshot(term2)?.exited, true);

    assert.equal(manager.closeTerminal(term1), true);
    assert.equal(manager.closeTerminal(term1), false);
    assert.equal(manager.disposeAll(), 1);
    assert.deepEqual(fake.closed, ["term-1", "term-2"]);
  });

  void it("places the IME textarea at cursor coordinates and clamps within canvas bounds", () => {
    const rect = resolveTerminalImeRect(
      { left: 120, top: 40, width: 400, height: 240 },
      8,
      { cellH: 20 },
      { col: 10, row: 5 },
    );
    assert.deepEqual(rect, { left: 204, top: 144, width: 400, height: 20 });

    const clamped = resolveTerminalImeRect(
      { left: 10, top: 20, width: 100, height: 60 },
      8,
      { cellH: 20 },
      { col: 99, row: 99 },
    );
    assert.deepEqual(clamped, { left: 98, top: 56, width: 100, height: 20 });
  });

  void it("resolves Ghostty font family, size, and cell height adjustments for Canvas 2D", () => {
    const custom = resolveTerminalTypography(
      {
        terminalFontFamily: ["JetBrains Mono", 'My "Quoted" Font'],
        terminalFontFamilyBold: ["JetBrains Mono Bold"],
        terminalBoldWeight: 650,
        terminalFontSize: 16,
        terminalCellHeightScale: 1.25,
        terminalCellHeightPixels: 2,
        terminalLigatures: false,
      },
      { ascent: 14, descent: 6 },
    );
    assert.equal(
      custom.font,
      '16px "JetBrains Mono", "My \\"Quoted\\" Font", Menlo, Consolas, "DejaVu Sans Mono", monospace',
    );
    assert.equal(
      custom.boldFont,
      '650 16px "JetBrains Mono Bold", "JetBrains Mono", "My \\"Quoted\\" Font", Menlo, Consolas, "DejaVu Sans Mono", monospace',
    );
    assert.equal(custom.ligatures, false);
    assert.equal(custom.cellH, 27);
    assert.equal(custom.baseline, 18);
  });

  void it("forwards defaultShell/defaultDark and per-request overrides to terminalSpawn", () => {
    const fake = createFakeTerminalBridge();
    const manager = new TerminalManager({
      native: fake.bridge,
      clipboard: { readText: () => Promise.resolve(""), writeText: () => {} },
      openExternal: () => {},
    });
    manager.defaultShell = "/bin/zsh";
    manager.defaultDark = false;
    manager.spawnTerminal({
      komaId: termA,
      cols: 80,
      rows: 24,
      cellPxW: 8,
      cellPxH: 16,
      bounds: { x: 0, y: 0, width: 640, height: 384, dpiScale: 1 },
    });
    manager.spawnTerminal({
      komaId: termB,
      cols: 80,
      rows: 24,
      cellPxW: 8,
      cellPxH: 16,
      bounds: { x: 0, y: 0, width: 640, height: 384, dpiScale: 1 },
      shell: "/bin/bash",
      dark: true,
    });
    assert.equal(fake.spawned[0]?.shell, "/bin/zsh");
    assert.equal(fake.spawned[0]?.dark, false);
    assert.equal(fake.spawned[1]?.shell, "/bin/bash");
    assert.equal(fake.spawned[1]?.dark, true);
  });

  void it("emits onContextMenu on right-press only when sendMouse returns false", async () => {
    const fake = createFakeTerminalBridge();
    const events: Array<{
      komaId: string;
      clientX: number;
      clientY: number;
      selectedText: string | null;
      linkUrl: string | null;
    }> = [];
    let captureMouse = false;
    fake.bridge.terminalSendMouse = () => captureMouse;
    fake.links.set("term-rc:2:1", "https://example.com");

    const manager = new TerminalManager({
      native: fake.bridge,
      clipboard: { readText: () => Promise.resolve(""), writeText: () => {} },
      openExternal: () => {},
      events: {
        onContextMenu: (ev) => events.push(ev),
      },
    });
    manager.spawnTerminal({
      komaId: termRc,
      cols: 80,
      rows: 24,
      cellPxW: 10,
      cellPxH: 20,
      bounds: { x: 0, y: 0, width: 800, height: 480, dpiScale: 1 },
    });

    const mouseInput: TerminalMouseInput = {
      x: 25,
      y: 25,
      widthPx: 800,
      heightPx: 480,
      cellWidthPx: 10,
      cellHeightPx: 20,
      action: "press",
      button: "right",
      mods: { shift: false, control: false, alt: false, logo: false },
      anyButtonPressed: true,
    };

    captureMouse = true;
    await manager.surfaceAction(termRc, {
      kind: "mouse",
      input: mouseInput,
      taps: 1,
      clientX: 120,
      clientY: 140,
    });
    assert.equal(events.length, 0);

    captureMouse = false;
    await manager.surfaceAction(termRc, {
      kind: "mouse",
      input: mouseInput,
      taps: 1,
      clientX: 120,
      clientY: 140,
    });
    assert.deepEqual(events, [
      {
        komaId: "term-rc",
        clientX: 120,
        clientY: 140,
        selectedText: "selected:term-rc",
        linkUrl: "https://example.com",
      },
    ]);
  });

  void it("deduplicates terminalResize calls and syncs hidden layout bounds only at zoom 1.0", () => {
    const fake = createFakeTerminalBridge();
    const manager = new TerminalManager({
      native: fake.bridge,
      clipboard: { readText: () => Promise.resolve(""), writeText: () => {} },
      openExternal: () => {},
    });
    const bounds = { x: 0, y: 0, width: 640, height: 384, dpiScale: 2 };
    manager.spawnTerminal({
      komaId: termA,
      cols: 80,
      rows: 24,
      cellPxW: 8,
      cellPxH: 16,
      bounds,
    });

    // Same grid as spawn is skipped.
    manager.resize(termA, 80, 24, 8, 16);
    assert.equal(fake.resizes.length, 0);

    // Syncing layout bounds resizes once, then deduplicates identical calls.
    const metrics = { cellW: 8, cellH: 16, dpr: 2 };
    manager.syncLayoutBounds(termA, { x: 0, y: 0, width: 808, height: 488, dpiScale: 2 }, metrics);
    manager.syncLayoutBounds(termA, { x: 0, y: 0, width: 808, height: 488, dpiScale: 2 }, metrics);
    assert.deepEqual(fake.resizes, [
      { komaId: "term-a", cols: 100, rows: 30, cellPxW: 16, cellPxH: 32 },
    ]);

    // Zoomed terminals keep their Renderer-measured grid instead of being overwritten by 1.0 metrics.
    manager.adjustZoom(termA, 2);
    manager.syncLayoutBounds(termA, { x: 0, y: 0, width: 408, height: 248, dpiScale: 2 }, metrics);
    assert.equal(fake.resizes.length, 1);
  });
});
