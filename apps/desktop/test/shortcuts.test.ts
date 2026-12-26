import assert from "node:assert/strict";
import { it } from "node:test";
import {
  buildApplicationMenuTemplate,
  matchWorkspaceShortcut,
  workspaceMenuItems,
} from "../src/features/workspace/shortcuts.main.js";
import {
  createInputRouterState,
  keyEventToChord,
  routeKeyInput,
} from "../src/features/workspace/input-router.shared.js";
import type { ModeShortcutBinding, WorkspaceShortcutBinding } from "../src/shared/contract.js";

void it("routes Ctrl+, through matchWorkspaceShortcut outside IME", () => {
  const input = {
    code: "Comma",
    control: true,
    alt: false,
    shift: false,
    meta: false,
    isComposing: false,
  };
  const remapped: WorkspaceShortcutBinding[] = [{ action: "palette", chord: "ctrl+comma" }];
  assert.equal(matchWorkspaceShortcut(remapped, input), "palette");
  assert.equal(matchWorkspaceShortcut([], input), undefined);
  assert.equal(matchWorkspaceShortcut(remapped, { ...input, isComposing: true }), undefined);
  assert.equal(matchWorkspaceShortcut(remapped, { ...input, shift: true }), undefined);
  assert.equal(matchWorkspaceShortcut(remapped, { ...input, code: "KeyC" }), undefined);
});

void it("binds only configured Workspace chords without removing unbound menu commands", () => {
  const items = workspaceMenuItems(
    [
      { action: "toggle-overview", chord: "shift+cmd+y" },
      { action: "toggle-input-mode", chord: "ctrl+comma" },
      { action: "palette", chord: "shift+a" },
      { action: "sheet-overlay", chord: "alt+s" },
    ],
    () => {},
  );
  assert.deepEqual(
    items.map(({ label, accelerator }) => [label, accelerator]),
    [
      ["Overview", "Shift+Command+Y"],
      ["Palette", undefined],
      ["Koma Mode / Content Input", "Control+,"],
      ["Sheets", "Alt+S"],
    ],
  );
});

void it("routes koma and overview keys through configured bindings and ignores unbound defaults", () => {
  assert.equal(keyEventToChord({ key: "H", code: "KeyH", shiftKey: true }), "shift+h");
  assert.equal(keyEventToChord({ key: "?", code: "Slash", shiftKey: true }), "?");

  const komaBindings: ModeShortcutBinding[] = [
    { chord: "z", action: "close-focused-koma" },
    { chord: "shift+h", action: "move-koma-left" },
  ];
  const komaState = createInputRouterState("koma-mode");
  assert.deepEqual(
    routeKeyInput(komaState, { key: "z", code: "KeyZ" }, { komaShortcuts: komaBindings }),
    { kind: "command", command: { op: "close-focused-koma" } },
  );
  assert.deepEqual(
    routeKeyInput(
      komaState,
      { key: "H", code: "KeyH", shiftKey: true },
      { komaShortcuts: komaBindings },
    ),
    { kind: "command", command: { op: "move-focused-koma", delta: -1 } },
  );
  assert.deepEqual(
    routeKeyInput(komaState, { key: "x", code: "KeyX" }, { komaShortcuts: komaBindings }),
    { kind: "overlay-handled" },
  );

  const overviewBindings: ModeShortcutBinding[] = [
    { chord: "q", action: "exit-overview" },
    { chord: "equals", action: "overview-zoom-in" },
  ];
  const overviewState = createInputRouterState("overview");
  assert.deepEqual(
    routeKeyInput(
      overviewState,
      { key: "q", code: "KeyQ" },
      { overviewShortcuts: overviewBindings },
    ),
    { kind: "command", command: { op: "exit-overview" } },
  );
  assert.deepEqual(
    routeKeyInput(
      overviewState,
      { key: "=", code: "Equal" },
      { overviewShortcuts: overviewBindings },
    ),
    { kind: "overview-zoom", delta: 1 },
  );
  assert.deepEqual(
    routeKeyInput(
      overviewState,
      { key: "o", code: "KeyO" },
      { overviewShortcuts: overviewBindings },
    ),
    { kind: "overlay-handled" },
  );
});

void it("builds application menu without Electron default close/reload/devtools hijack", () => {
  const triggered: string[] = [];
  const template = buildApplicationMenuTemplate(
    [
      { action: "close-focused-koma", chord: "cmd+w" },
      { action: "reload-focused-web", chord: "cmd+r" },
      { action: "open-devtools", chord: "alt+cmd+i" },
    ],
    (action) => triggered.push(action),
    "darwin",
  );
  const allItems = template.flatMap((menu) => (Array.isArray(menu.submenu) ? menu.submenu : []));
  assert.equal(
    allItems.some((item) => item.role === "close" || item.role === "reload"),
    false,
  );
  const workspace = template.find((menu) => menu.label === "Workspace");
  assert.ok(workspace && Array.isArray(workspace.submenu));
  const closeItem = workspace.submenu.find((item) => item.accelerator === "Command+W");
  assert.ok(closeItem && typeof closeItem.click === "function");
  closeItem.click();
  assert.deepEqual(triggered, ["close-focused-koma"]);
});

void it("matches Alt+Arrow, Cmd+Alt+Arrow, and Ctrl+Tab workspace shortcuts in before-input-event", () => {
  const bindings: WorkspaceShortcutBinding[] = [
    { action: "focus-prev-koma", chord: "alt+left" },
    { action: "focus-next-koma", chord: "alt+cmd+right" },
    { action: "move-koma-left", chord: "alt+shift+cmd+left" },
    { action: "switch-sheet-next-wrap", chord: "ctrl+tab" },
  ];
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "ArrowLeft",
      control: false,
      alt: true,
      shift: false,
      meta: false,
      isComposing: false,
    }),
    "focus-prev-koma",
  );
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "ArrowRight",
      control: false,
      alt: true,
      shift: false,
      meta: true,
      isComposing: false,
    }),
    "focus-next-koma",
  );
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "ArrowLeft",
      control: false,
      alt: true,
      shift: true,
      meta: true,
      isComposing: false,
    }),
    "move-koma-left",
  );
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "Tab",
      control: true,
      alt: false,
      shift: false,
      meta: false,
      isComposing: false,
    }),
    "switch-sheet-next-wrap",
  );
});

void it("maps extended punctuation, function, navigation, and numpad keys and menu labels", () => {
  const bindings: WorkspaceShortcutBinding[] = [
    { action: "duplicate-focused-koma", chord: "cmd+period" },
    { action: "drawer", chord: "ctrl+backtick" },
    { action: "notifications", chord: "alt+backslash" },
    { action: "status", chord: "ctrl+quote" },
    { action: "reload-config", chord: "cmd+f5" },
    { action: "cycle-width-preset", chord: "alt+pagedown" },
    { action: "reopen-closed-koma", chord: "shift+cmd+delete" },
    { action: "switch-sheet-3", chord: "cmd+3" },
  ];
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "Period",
      control: false,
      alt: false,
      shift: false,
      meta: true,
      isComposing: false,
    }),
    "duplicate-focused-koma",
  );
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "Backquote",
      control: true,
      alt: false,
      shift: false,
      meta: false,
      isComposing: false,
    }),
    "drawer",
  );
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "F5",
      control: false,
      alt: false,
      shift: false,
      meta: true,
      isComposing: false,
    }),
    "reload-config",
  );
  assert.equal(
    matchWorkspaceShortcut(bindings, {
      code: "Numpad3",
      control: false,
      alt: false,
      shift: false,
      meta: true,
      isComposing: false,
    }),
    "switch-sheet-3",
  );
  assert.equal(keyEventToChord({ key: ".", code: "Period", metaKey: true }), "cmd+period");
  assert.equal(keyEventToChord({ key: "F5", code: "F5", ctrlKey: true }), "ctrl+f5");
  assert.equal(keyEventToChord({ key: "PageUp", code: "PageUp" }), "pageup");
  assert.equal(keyEventToChord({ key: "Backspace", code: "Backspace" }), "backspace");

  const items = workspaceMenuItems(bindings, () => {});
  const labels = new Set(items.map((item) => item.label));
  assert.ok(labels.has("Duplicate Koma"));
  assert.ok(labels.has("Drawer"));
  assert.ok(labels.has("Notifications"));
  assert.ok(labels.has("Status"));
  assert.ok(labels.has("Reload Config"));
  assert.ok(labels.has("Cycle Width Preset"));
  assert.ok(labels.has("Reopen Closed Koma"));
});

void it("routes width-mode keys from widthShortcuts without mutating router mode on exit", () => {
  const widthShortcuts: ModeShortcutBinding[] = [
    { chord: "f", action: "toggle-maximize-focused-koma" },
    { chord: "c", action: "center-focused-koma" },
    { chord: "2", action: "apply-width-preset-2" },
    { chord: "shift+equals", action: "resize-koma-wider" },
    { chord: "shift+semicolon", action: "resize-koma-wider" },
    { chord: "minus", action: "resize-koma-narrower" },
    { chord: "w", action: "cycle-width-preset" },
    { chord: "esc", action: "enter-content-input" },
    { chord: "enter", action: "enter-content-input" },
    { chord: "i", action: "enter-content-input" },
  ];
  const state = createInputRouterState("width-mode");
  assert.deepEqual(routeKeyInput(state, { key: "f", code: "KeyF" }, { widthShortcuts }), {
    kind: "command",
    command: { op: "toggle-maximize-focused-koma" },
  });
  assert.deepEqual(routeKeyInput(state, { key: "c", code: "KeyC" }, { widthShortcuts }), {
    kind: "center-focused-koma",
  });
  assert.deepEqual(routeKeyInput(state, { key: "2", code: "Digit2" }, { widthShortcuts }), {
    kind: "command",
    command: { op: "apply-width-preset", index: 1 },
  });
  assert.deepEqual(
    routeKeyInput(state, { key: "+", code: "Equal", shiftKey: true }, { widthShortcuts }),
    {
      kind: "command",
      command: { op: "resize-focused-koma", step: 1 },
    },
  );
  assert.deepEqual(
    routeKeyInput(state, { key: "+", code: "Semicolon", shiftKey: true }, { widthShortcuts }),
    {
      kind: "command",
      command: { op: "resize-focused-koma", step: 1 },
    },
  );
  assert.deepEqual(routeKeyInput(state, { key: "-", code: "Minus" }, { widthShortcuts }), {
    kind: "command",
    command: { op: "resize-focused-koma", step: -1 },
  });
  assert.deepEqual(routeKeyInput(state, { key: "w", code: "KeyW" }, { widthShortcuts }), {
    kind: "command",
    command: { op: "cycle-width-preset" },
  });
  assert.deepEqual(routeKeyInput(state, { key: "z", code: "KeyZ" }, { widthShortcuts }), {
    kind: "overlay-handled",
  });
  for (const key of ["Escape", "Enter", "i"]) {
    assert.deepEqual(routeKeyInput(state, { key }, { widthShortcuts }), {
      kind: "command",
      command: { op: "set-input-mode", mode: "content-input" },
    });
    assert.equal(state.mode, "width-mode");
  }

  // Unbound legacy Alt+* shortcuts forward to content instead of hijacking Content Input.
  const contentState = createInputRouterState("content-input");
  assert.deepEqual(routeKeyInput(contentState, { key: "d", code: "KeyD", altKey: true }), {
    kind: "forward-to-content",
  });
  assert.deepEqual(routeKeyInput(contentState, { key: "w", code: "KeyW", altKey: true }), {
    kind: "forward-to-content",
  });
});
