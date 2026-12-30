import assert from "node:assert/strict";
import { it } from "node:test";
import {
  buildApplicationMenuTemplate,
  matchWorkspaceShortcut,
} from "../src/features/workspace/shortcuts.main.js";
import {
  createInputRouterState,
  keyEventToChord,
  routeKeyInput,
} from "../src/features/workspace/input-router.shared.js";
import type { ModeShortcutBinding, WorkspaceShortcutBinding } from "../src/shared/contract.js";

const testActionLabels: Partial<Record<string, string>> = {
  "toggle-overview": "Toggle Overview",
  palette: "Open Palette",
  "toggle-input-mode": "Toggle Koma Mode",
  "sheet-overlay": "Toggle Sheet menu",
  "close-focused-koma": "Close Koma",
  "reload-focused-web": "Reload Web Koma",
  "open-devtools": "Open DevTools",
  "duplicate-focused-koma": "Duplicate Koma",
  drawer: "Toggle Drawer",
  notifications: "Toggle Notifications",
  status: "Toggle Status",
  "reload-config": "Reload config",
  "cycle-width-preset": "Cycle width preset",
  "reopen-closed-koma": "Reopen closed Koma",
  "focus-prev-koma": "Focus previous Koma",
  "switch-sheet-1": "Switch to Sheet 1",
  "switch-sheet-3": "Switch to Sheet 3",
};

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

  const paletteInputBindings: WorkspaceShortcutBinding[] = [
    { chord: "shift+cmd+t", input: ":zmx-new" },
  ];
  assert.deepEqual(
    matchWorkspaceShortcut(paletteInputBindings, {
      code: "KeyT",
      control: false,
      alt: false,
      shift: true,
      meta: true,
      isComposing: false,
    }),
    { kind: "palette-input", input: ":zmx-new" },
  );
  const triggered: unknown[] = [];
  const paletteTemplate = buildApplicationMenuTemplate(
    paletteInputBindings,
    testActionLabels,
    (action) => triggered.push(action),
    "darwin",
  );
  const workspaceSection = paletteTemplate.find((menu) => menu.label === "Workspace");
  assert.ok(workspaceSection && Array.isArray(workspaceSection.submenu));
  const hiddenCustom = workspaceSection.submenu.find(
    (item) => item.accelerator === "Shift+Command+T",
  );
  assert.equal(hiddenCustom?.visible, false);
  hiddenCustom?.click?.();
  assert.deepEqual(triggered, [{ kind: "palette-input", input: ":zmx-new" }]);
});

void it("splits application menu into Workspace, Sheet, and View with labels from actionLabels", () => {
  const template = buildApplicationMenuTemplate(
    [
      { action: "toggle-overview", chord: "shift+cmd+y" },
      { action: "toggle-input-mode", chord: "ctrl+comma" },
      { action: "palette", chord: "shift+a" },
      { action: "sheet-overlay", chord: "alt+s" },
      { action: "focus-prev-koma", chord: "alt+left" },
      { action: "focus-prev-koma", chord: "alt+cmd+left" },
      { action: "switch-sheet-1", chord: "alt+cmd+1" },
    ],
    testActionLabels,
    () => {},
    "darwin",
  );
  const section = (label: string) => {
    const found = template.find((menu) => menu.label === label);
    assert.ok(found && Array.isArray(found.submenu), `missing menu section ${label}`);
    return found.submenu;
  };
  const visibleItems = (
    items: typeof template extends (infer S)[]
      ? S extends { submenu?: infer M }
        ? M
        : never
      : never,
  ) => (items ?? []).filter((item) => item.type !== "separator" && item.visible !== false);

  const workspace = section("Workspace");
  assert.deepEqual(
    visibleItems(workspace).map(({ label, accelerator }) => [label, accelerator]),
    [
      ["Open Palette", undefined],
      ["Toggle Koma Mode", "Control+,"],
      ["Focus previous Koma", "Alt+Left"],
    ],
  );
  const hiddenFocus = workspace.find((item) => item.accelerator === "Alt+Command+Left");
  assert.equal(hiddenFocus?.visible, false);

  const sheet = section("Sheet");
  assert.deepEqual(
    visibleItems(sheet).map(({ label, accelerator, submenu }) => [
      label,
      accelerator,
      Array.isArray(submenu) ? submenu.length : undefined,
    ]),
    [
      ["Toggle Sheet menu", "Alt+S", undefined],
      ["Switch to Sheet", undefined, 1],
    ],
  );

  const view = section("View");
  assert.deepEqual(
    visibleItems(view).map(({ label, accelerator }) => [label, accelerator]),
    [["Toggle Overview", "Shift+Command+Y"]],
  );
});

void it("routes koma and overview keys through configured bindings and ignores unbound defaults", () => {
  assert.equal(keyEventToChord({ key: "H", code: "KeyH", shiftKey: true }), "shift+h");
  assert.equal(keyEventToChord({ key: "?", code: "Slash", shiftKey: true }), "?");

  const komaBindings: ModeShortcutBinding[] = [
    { chord: "z", action: "close-focused-koma" },
    { chord: "shift+h", action: "move-koma-left" },
    { chord: "t", input: ":zmx-new" },
  ];
  const komaState = createInputRouterState("koma-mode");
  assert.deepEqual(
    routeKeyInput(komaState, { key: "z", code: "KeyZ" }, { komaShortcuts: komaBindings }),
    { kind: "command", command: { op: "close-focused-koma" } },
  );
  assert.deepEqual(
    routeKeyInput(komaState, { key: "t", code: "KeyT" }, { komaShortcuts: komaBindings }),
    { kind: "command", command: { op: "palette-open", target: ":zmx-new" } },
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
  const triggered: unknown[] = [];
  const template = buildApplicationMenuTemplate(
    [
      { action: "close-focused-koma", chord: "cmd+w" },
      { action: "reload-focused-web", chord: "cmd+r" },
      { action: "open-devtools", chord: "alt+cmd+i" },
    ],
    testActionLabels,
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

  const template = buildApplicationMenuTemplate(bindings, testActionLabels, () => {}, "darwin");
  const allLabels = new Set<string | undefined>();
  for (const menu of template) {
    for (const item of menu.submenu ?? []) {
      allLabels.add(item.label);
      for (const sub of item.submenu ?? []) {
        allLabels.add(sub.label);
      }
    }
  }
  assert.ok(allLabels.has("Duplicate Koma"));
  assert.ok(allLabels.has("Toggle Drawer"));
  assert.ok(allLabels.has("Toggle Notifications"));
  assert.ok(allLabels.has("Toggle Status"));
  assert.ok(allLabels.has("Reload config"));
  assert.ok(allLabels.has("Cycle width preset"));
  assert.ok(allLabels.has("Reopen closed Koma"));
  assert.ok(allLabels.has("Switch to Sheet"));
  assert.ok(allLabels.has("Switch to Sheet 3"));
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
