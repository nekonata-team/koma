import type { MenuItemConstructorOptions } from "electron";
import type { DesktopWorkspaceShortcut, WorkspaceShortcut } from "../../platform/contract.js";
import { buildChord, normalizeCodeName } from "./input-router.shared.js";

const alwaysVisibleActions = new Set<WorkspaceShortcut>([
  "palette",
  "toggle-input-mode",
  "sheet-overlay",
  "toggle-overview",
]);

type MenuEntrySpec =
  | WorkspaceShortcut
  | { type: "separator" }
  | { label: string; actions: readonly WorkspaceShortcut[] };

const workspaceMenuSpec = [
  "palette",
  "toggle-input-mode",
  "enter-content-input",
  { type: "separator" },
  "create-terminal",
  "duplicate-focused-koma",
  "rename-focused-koma",
  "close-focused-koma",
  "close-focused-koma-focus-left",
  "reopen-closed-koma",
  { type: "separator" },
  "focus-prev-koma",
  "focus-next-koma",
  "move-koma-left",
  "move-koma-right",
  { type: "separator" },
  "width-mode",
  "toggle-maximize-focused-koma",
  "resize-koma-wider",
  "resize-koma-narrower",
  "cycle-width-preset",
  "center-focused-koma",
  { type: "separator" },
  "drawer",
  "stow-focused-to-drawer",
  "notifications",
  "status",
  "shortcuts",
  { type: "separator" },
  "screenshot-focused-koma",
  "copy-focused-koma-screenshot",
  "copy-focused-koma-id",
  "copy-current-sheet-id",
  { type: "separator" },
  "reload-config",
] as const satisfies readonly MenuEntrySpec[];

const sheetMenuSpec = [
  "sheet-overlay",
  "add-sheet",
  "rename-current-sheet",
  "request-close-current-sheet",
  { type: "separator" },
  "switch-sheet-prev",
  "switch-sheet-next",
  "switch-sheet-prev-wrap",
  "switch-sheet-next-wrap",
  "move-koma-sheet-prev",
  "move-koma-sheet-next",
  { type: "separator" },
  {
    label: "Switch to Sheet",
    actions: [
      "switch-sheet-1",
      "switch-sheet-2",
      "switch-sheet-3",
      "switch-sheet-4",
      "switch-sheet-5",
      "switch-sheet-6",
      "switch-sheet-7",
      "switch-sheet-8",
      "switch-sheet-9",
    ],
  },
] as const satisfies readonly MenuEntrySpec[];

const viewMenuSpec = [
  "toggle-overview",
  "exit-overview",
  "overview-zoom-in",
  "overview-zoom-out",
  "overview-zoom-reset",
  { type: "separator" },
  "edit-focused-url",
  "history-back-focused-web",
  "history-forward-focused-web",
  "reload-focused-web",
  { type: "separator" },
  "content-zoom-in",
  "content-zoom-out",
  "content-zoom-reset",
  { type: "separator" },
  "toggle-vimium",
  "open-devtools",
] as const satisfies readonly MenuEntrySpec[];

type SpecAction<T> = T extends WorkspaceShortcut
  ? T
  : T extends { actions: readonly (infer A)[] }
    ? A
    : never;

type MenuAction =
  | SpecAction<(typeof workspaceMenuSpec)[number]>
  | SpecAction<(typeof sheetMenuSpec)[number]>
  | SpecAction<(typeof viewMenuSpec)[number]>;

const menuActionSet = new Set<string>();
for (const spec of [...workspaceMenuSpec, ...sheetMenuSpec, ...viewMenuSpec]) {
  if (typeof spec === "string") {
    menuActionSet.add(spec);
  } else if ("actions" in spec) {
    for (const action of spec.actions) menuActionSet.add(action);
  }
}

function isMenuAction(action: string): action is WorkspaceShortcut {
  // Compile-time check: every WorkspaceShortcut must belong to a menu section.
  const exhaustive: [Exclude<WorkspaceShortcut, MenuAction>] extends [never] ? true : never = true;
  return exhaustive && menuActionSet.has(action);
}

const modifierNames = new Map([
  ["cmd", "Command"],
  ["ctrl", "Control"],
  ["alt", "Alt"],
  ["shift", "Shift"],
]);
const keyNames = new Map([
  ["comma", ","],
  ["period", "."],
  ["minus", "-"],
  ["equals", "="],
  ["plus", "Plus"],
  ["semicolon", ";"],
  ["quote", "'"],
  ["slash", "/"],
  ["backslash", "\\"],
  ["backtick", "`"],
  ["lbracket", "["],
  ["rbracket", "]"],
  ["esc", "Escape"],
  ["tab", "Tab"],
  ["enter", "Enter"],
  ["space", "Space"],
  ["backspace", "Backspace"],
  ["delete", "Delete"],
  ["insert", "Insert"],
  ["left", "Left"],
  ["right", "Right"],
  ["up", "Up"],
  ["down", "Down"],
  ["home", "Home"],
  ["end", "End"],
  ["pageup", "PageUp"],
  ["pagedown", "PageDown"],
  ["f1", "F1"],
  ["f2", "F2"],
  ["f3", "F3"],
  ["f4", "F4"],
  ["f5", "F5"],
  ["f6", "F6"],
  ["f7", "F7"],
  ["f8", "F8"],
  ["f9", "F9"],
  ["f10", "F10"],
  ["f11", "F11"],
  ["f12", "F12"],
]);

export function menuAccelerator(chord: string): string | undefined {
  const modifiers = chord.split("+");
  const key = modifiers.pop();
  // Leave typing and Shift-only keys to the focused text/IME surface.
  if (!key || !modifiers.some((modifier) => modifier !== "shift")) return undefined;
  const names = modifiers.map((modifier) => modifierNames.get(modifier));
  if (names.some((name) => name === undefined)) return undefined;
  return [...names, keyNames.get(key) ?? key.charAt(0).toUpperCase() + key.slice(1)].join("+");
}

function inputToChord(
  input: Pick<Electron.Input, "code" | "control" | "shift" | "alt" | "meta" | "isComposing">,
): string | undefined {
  if (input.isComposing) return undefined;
  if (!input.control && !input.alt && !input.meta) return undefined;
  const key = normalizeCodeName(input.code);
  if (!key) return undefined;
  return buildChord(key, {
    ctrl: input.control,
    alt: input.alt,
    shift: input.shift,
    meta: input.meta,
  });
}

export type ShortcutBindingLike = DesktopWorkspaceShortcut;
export type WorkspaceShortcutMatch = WorkspaceShortcut | { kind: "palette-input"; input: string };

// Electron's menu can bypass or drop non-Command / arrow accelerators on focused WebContents.
export function matchWorkspaceShortcut(
  bindings: readonly ShortcutBindingLike[],
  input: Pick<Electron.Input, "code" | "control" | "shift" | "alt" | "meta" | "isComposing">,
): WorkspaceShortcutMatch | undefined {
  const chord = inputToChord(input);
  if (!chord) return undefined;
  const binding = bindings.find((item) => item.chord === chord);
  if (!binding) return undefined;
  if (binding.input) return { kind: "palette-input", input: binding.input };
  return binding.action && isMenuAction(binding.action) ? binding.action : undefined;
}

type ActionLabels = Partial<Record<string, string>>;
type MenuItem = Omit<MenuItemConstructorOptions, "click" | "submenu"> & {
  click?: () => void;
  submenu?: MenuItem[];
};
type MenuSection = Omit<MenuItemConstructorOptions, "submenu"> & {
  submenu?: MenuItem[];
};

function actionMenuItems(
  action: WorkspaceShortcut,
  bindings: readonly ShortcutBindingLike[],
  actionLabels: ActionLabels,
  run: (action: WorkspaceShortcut) => void,
): MenuItem[] {
  const label = actionLabels[action] ?? action;
  const click = () => run(action);
  const matched = bindings.flatMap((binding) => {
    if (binding.action !== action) return [];
    const accelerator = menuAccelerator(binding.chord);
    return accelerator ? [accelerator] : [];
  });
  if (matched.length === 0) {
    // Unbinding the key does not remove always-visible menu commands.
    return alwaysVisibleActions.has(action) ? [{ label, click }] : [];
  }
  // Rust sorts user overrides ahead of defaults so index 0 is the displayed accelerator.
  return matched.map((accelerator, index) => {
    const item: MenuItem = { label, accelerator, click };
    if (index > 0) item.visible = false;
    return item;
  });
}

function buildMenuSectionItems(
  specs: readonly MenuEntrySpec[],
  bindings: readonly ShortcutBindingLike[],
  actionLabels: ActionLabels,
  run: (action: WorkspaceShortcut) => void,
): MenuItem[] {
  const raw: MenuItem[] = [];
  for (const spec of specs) {
    if (typeof spec === "string") {
      raw.push(...actionMenuItems(spec, bindings, actionLabels, run));
    } else if ("type" in spec) {
      raw.push({ type: "separator" });
    } else {
      const submenu = spec.actions.flatMap((action) =>
        actionMenuItems(action, bindings, actionLabels, run),
      );
      if (submenu.some((item) => item.visible !== false)) {
        raw.push({ label: spec.label, submenu });
      }
    }
  }
  const cleaned: MenuItem[] = [];
  let hasVisibleSinceSeparator = false;
  for (const item of raw) {
    if (item.type === "separator") {
      if (!hasVisibleSinceSeparator) continue;
      cleaned.push(item);
      hasVisibleSinceSeparator = false;
      continue;
    }
    cleaned.push(item);
    if (item.visible !== false) hasVisibleSinceSeparator = true;
  }
  if (!hasVisibleSinceSeparator && cleaned.length > 0) {
    // Keep trailing hidden items for accelerator registration, dropping only the orphan separator before them.
    const sepIndex = cleaned.findLastIndex((item) => item.type === "separator");
    if (sepIndex !== -1) cleaned.splice(sepIndex, 1);
  }
  return cleaned;
}

export function buildApplicationMenuTemplate(
  bindings: readonly ShortcutBindingLike[],
  actionLabels: ActionLabels,
  run: (action: WorkspaceShortcutMatch) => void,
  platform: NodeJS.Platform = process.platform,
): MenuSection[] {
  const template: MenuSection[] = [];
  if (platform === "darwin") {
    template.push({ role: "appMenu" });
  }
  template.push({
    label: "Edit",
    submenu: [
      { role: "undo" },
      { role: "redo" },
      { type: "separator" },
      { role: "cut" },
      { role: "copy" },
      { role: "paste" },
      { role: "selectAll" },
    ],
  });
  for (const [label, specs] of [
    ["Workspace", workspaceMenuSpec],
    ["Sheet", sheetMenuSpec],
    ["View", viewMenuSpec],
  ] as const) {
    const submenu = buildMenuSectionItems(specs, bindings, actionLabels, run);
    if (label === "Workspace") {
      for (const binding of bindings) {
        if (!binding.input) continue;
        const accelerator = menuAccelerator(binding.chord);
        if (!accelerator) continue;
        const input = binding.input;
        submenu.push({
          label: input,
          accelerator,
          visible: false,
          click: () => run({ kind: "palette-input", input }),
        });
      }
    }
    if (submenu.length > 0) {
      template.push({ label, submenu });
    }
  }
  template.push({
    label: "Window",
    submenu:
      platform === "darwin"
        ? [{ role: "minimize" }, { role: "zoom" }, { type: "separator" }, { role: "front" }]
        : [{ role: "minimize" }],
  });
  return template;
}
