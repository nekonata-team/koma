import type { MenuItemConstructorOptions } from "electron";
import type { WorkspaceShortcut } from "../../shared/contract.js";

const coreLabels = {
  "toggle-overview": "Overview",
  palette: "Palette",
  "toggle-input-mode": "Koma Mode / Content Input",
  "sheet-overlay": "Sheets",
} satisfies Partial<Record<WorkspaceShortcut, string>>;

const extraLabels = {
  "create-terminal": "New Terminal",
  "add-sheet": "New Sheet",
  "duplicate-focused-koma": "Duplicate Koma",
  "edit-focused-url": "Edit URL",
  "rename-focused-koma": "Rename Koma",
  "rename-current-sheet": "Rename Sheet",
  "close-focused-koma": "Close Koma",
  "close-focused-koma-focus-left": "Close Koma (Focus Left)",
  "reopen-closed-koma": "Reopen Closed Koma",
  "request-close-current-sheet": "Close Sheet",
  "exit-overview": "Exit Overview",
  "overview-zoom-in": "Overview Zoom In",
  "overview-zoom-out": "Overview Zoom Out",
  "overview-zoom-reset": "Overview Reset Zoom",
  "toggle-maximize-focused-koma": "Toggle Maximize Koma",
  "resize-koma-wider": "Widen Koma",
  "resize-koma-narrower": "Narrow Koma",
  "width-mode": "Width Mode",
  "cycle-width-preset": "Cycle Width Preset",
  "center-focused-koma": "Center Focused Koma",
  drawer: "Drawer",
  "stow-focused-to-drawer": "Stow Koma to Drawer",
  notifications: "Notifications",
  status: "Status",
  shortcuts: "Keyboard Shortcuts",
  "enter-content-input": "Enter Content Input",
  "toggle-vimium": "Toggle Vimium",
  "reload-focused-web": "Reload Web Koma",
  "history-back-focused-web": "Back",
  "history-forward-focused-web": "Forward",
  "content-zoom-in": "Zoom In",
  "content-zoom-out": "Zoom Out",
  "content-zoom-reset": "Reset Zoom",
  "open-devtools": "Toggle Web DevTools",
  "screenshot-focused-koma": "Save Koma Screenshot",
  "copy-focused-koma-screenshot": "Copy Koma Screenshot",
  "copy-focused-koma-id": "Copy Koma ID",
  "copy-current-sheet-id": "Copy Sheet ID",
  "reload-config": "Reload Config",
  "focus-prev-koma": "Focus Previous Koma",
  "focus-next-koma": "Focus Next Koma",
  "move-koma-left": "Move Koma Left",
  "move-koma-right": "Move Koma Right",
  "switch-sheet-prev": "Previous Sheet",
  "switch-sheet-next": "Next Sheet",
  "switch-sheet-prev-wrap": "Previous Sheet (Wrap)",
  "switch-sheet-next-wrap": "Next Sheet (Wrap)",
  "move-koma-sheet-prev": "Move Koma to Previous Sheet",
  "move-koma-sheet-next": "Move Koma to Next Sheet",
  "switch-sheet-1": "Switch to Sheet 1",
  "switch-sheet-2": "Switch to Sheet 2",
  "switch-sheet-3": "Switch to Sheet 3",
  "switch-sheet-4": "Switch to Sheet 4",
  "switch-sheet-5": "Switch to Sheet 5",
  "switch-sheet-6": "Switch to Sheet 6",
  "switch-sheet-7": "Switch to Sheet 7",
  "switch-sheet-8": "Switch to Sheet 8",
  "switch-sheet-9": "Switch to Sheet 9",
} satisfies Record<Exclude<WorkspaceShortcut, keyof typeof coreLabels>, string>;

function isCoreAction(action: string): action is keyof typeof coreLabels {
  return Object.hasOwn(coreLabels, action);
}

function isExtraAction(action: string): action is keyof typeof extraLabels {
  return Object.hasOwn(extraLabels, action);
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

const inputCodeNames = new Map([
  ["Comma", "comma"],
  ["Period", "period"],
  ["NumpadDecimal", "period"],
  ["Minus", "minus"],
  ["NumpadSubtract", "minus"],
  ["Equal", "equals"],
  ["NumpadAdd", "plus"],
  ["NumpadMultiply", "multiply"],
  ["NumpadDivide", "divide"],
  ["Semicolon", "semicolon"],
  ["Quote", "quote"],
  ["Slash", "slash"],
  ["Backslash", "backslash"],
  ["Backquote", "backtick"],
  ["BracketLeft", "lbracket"],
  ["BracketRight", "rbracket"],
  ["Escape", "esc"],
  ["Tab", "tab"],
  ["Enter", "enter"],
  ["NumpadEnter", "enter"],
  ["Space", "space"],
  ["Backspace", "backspace"],
  ["Delete", "delete"],
  ["Insert", "insert"],
  ["ArrowLeft", "left"],
  ["ArrowRight", "right"],
  ["ArrowUp", "up"],
  ["ArrowDown", "down"],
  ["Home", "home"],
  ["End", "end"],
  ["PageUp", "pageup"],
  ["PageDown", "pagedown"],
  ["F1", "f1"],
  ["F2", "f2"],
  ["F3", "f3"],
  ["F4", "f4"],
  ["F5", "f5"],
  ["F6", "f6"],
  ["F7", "f7"],
  ["F8", "f8"],
  ["F9", "f9"],
  ["F10", "f10"],
  ["F11", "f11"],
  ["F12", "f12"],
]);

function inputToChord(
  input: Pick<Electron.Input, "code" | "control" | "shift" | "alt" | "meta" | "isComposing">,
): string | undefined {
  if (input.isComposing) return undefined;
  if (!input.control && !input.alt && !input.meta) return undefined;
  let key: string | undefined;
  if (input.code.startsWith("Key") && input.code.length === 4) {
    key = input.code.slice(3).toLowerCase();
  } else if (input.code.startsWith("Digit") && input.code.length === 6) {
    key = input.code.slice(5);
  } else if (
    input.code.startsWith("Numpad") &&
    input.code.length === 7 &&
    /[0-9]/.test(input.code[6] ?? "")
  ) {
    key = input.code.slice(6);
  } else {
    key = inputCodeNames.get(input.code);
  }
  if (!key) return undefined;
  const parts: string[] = [];
  if (input.control) parts.push("ctrl");
  if (input.alt) parts.push("alt");
  if (input.shift) parts.push("shift");
  if (input.meta) parts.push("cmd");
  parts.push(key);
  return parts.join("+");
}

export interface ShortcutBindingLike {
  chord: string;
  action: string;
}

// Electron's menu can bypass or drop non-Command / arrow accelerators on focused WebContents.
export function matchWorkspaceShortcut(
  bindings: readonly ShortcutBindingLike[],
  input: Pick<Electron.Input, "code" | "control" | "shift" | "alt" | "meta" | "isComposing">,
): WorkspaceShortcut | undefined {
  const chord = inputToChord(input);
  if (!chord) return undefined;
  const action = bindings.find((binding) => binding.chord === chord)?.action;
  return action && (isCoreAction(action) || isExtraAction(action)) ? action : undefined;
}

export function controlCommaShortcut(
  bindings: readonly ShortcutBindingLike[],
  input: Pick<Electron.Input, "code" | "control" | "shift" | "alt" | "meta" | "isComposing">,
): WorkspaceShortcut | undefined {
  if (input.code !== "Comma" || !input.control || input.shift || input.alt || input.meta) {
    return undefined;
  }
  return matchWorkspaceShortcut(bindings, input);
}

type MenuItem = Omit<MenuItemConstructorOptions, "click"> & { click?: () => void };
type MenuSection = Omit<MenuItemConstructorOptions, "submenu"> & {
  submenu?: MenuItem[];
};

export function workspaceMenuItems(
  bindings: readonly ShortcutBindingLike[],
  run: (action: WorkspaceShortcut) => void,
): MenuItem[] {
  const coreActions = Object.keys(coreLabels).filter(isCoreAction);
  const items: MenuItem[] = coreActions.flatMap((action) => {
    const item = { label: coreLabels[action], click: () => run(action) };
    const matched = bindings.flatMap((binding) => {
      if (binding.action !== action) return [];
      const accelerator = menuAccelerator(binding.chord);
      return accelerator ? [{ ...item, accelerator }] : [];
    });
    // Unbinding the key does not remove the menu command.
    return matched.length > 0 ? matched : [item];
  });

  const seenExtra = new Set<string>();
  for (const binding of bindings) {
    const { action } = binding;
    if (!isExtraAction(action)) continue;
    const accelerator = menuAccelerator(binding.chord);
    if (!accelerator) continue;
    const visible = !seenExtra.has(action);
    seenExtra.add(action);
    items.push({
      label: extraLabels[action],
      accelerator,
      visible,
      click: () => run(action),
    });
  }
  return items;
}

export function buildApplicationMenuTemplate(
  bindings: readonly ShortcutBindingLike[],
  run: (action: WorkspaceShortcut) => void,
  platform: NodeJS.Platform = process.platform,
): MenuSection[] {
  const template: MenuSection[] = [];
  if (platform === "darwin") {
    template.push({ role: "appMenu" });
  }
  template.push(
    {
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
    },
    {
      label: "Workspace",
      submenu: workspaceMenuItems(bindings, run),
    },
    {
      label: "Window",
      submenu:
        platform === "darwin"
          ? [{ role: "minimize" }, { role: "zoom" }, { type: "separator" }, { role: "front" }]
          : [{ role: "minimize" }],
    },
  );
  return template;
}
