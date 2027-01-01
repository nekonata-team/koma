import type {
  DesktopAction,
  DesktopInputMode,
  DesktopWorkspaceShortcut,
} from "../../platform/generated/native.js";
import type { DesktopCommand, OverlayKind, UiAction } from "../../platform/commands.shared.js";

export type { OverlayKind };

export type InputModeKind = DesktopInputMode;
export type InputTargetKind = "overlay" | "koma-mode" | "koma-content";

export interface KeyEventLike {
  key: string;
  code?: string | undefined;
  altKey?: boolean | undefined;
  ctrlKey?: boolean | undefined;
  metaKey?: boolean | undefined;
  shiftKey?: boolean | undefined;
  isComposing?: boolean | undefined;
  keyCode?: number | undefined;
}

export interface KeyChordModifiers {
  ctrl?: boolean | undefined;
  alt?: boolean | undefined;
  shift?: boolean | undefined;
  meta?: boolean | undefined;
}

export interface ModeShortcutConfig {
  komaShortcuts?: readonly DesktopWorkspaceShortcut[] | undefined;
  overviewShortcuts?: readonly DesktopWorkspaceShortcut[] | undefined;
  widthShortcuts?: readonly DesktopWorkspaceShortcut[] | undefined;
}

export type RoutedInputAction =
  | { kind: "ignore-ime" }
  | { kind: "forward-to-content" }
  | { kind: "overlay-handled" }
  | { kind: "close-overlay"; restoreMode: InputModeKind }
  | UiAction
  | { kind: "command"; command: DesktopCommand };

export interface InputRouterState {
  activeOverlay: OverlayKind;
  mode: InputModeKind;
  modeBeforeOverlay: InputModeKind;
  composing: boolean;
}

export function createInputRouterState(
  initialMode: InputModeKind = "content-input",
): InputRouterState {
  return {
    activeOverlay: "none",
    mode: initialMode,
    modeBeforeOverlay: initialMode,
    composing: false,
  };
}

function isImeComposingEvent(state: InputRouterState, ev: KeyEventLike): boolean {
  return state.composing || Boolean(ev.isComposing) || ev.keyCode === 229;
}

export function openOverlayState(
  state: InputRouterState,
  overlay: Exclude<OverlayKind, "none">,
): void {
  if (state.activeOverlay === "none") {
    state.modeBeforeOverlay = state.mode;
  }
  state.activeOverlay = overlay;
}

export function closeOverlayState(
  state: InputRouterState,
  reason: "escape" | "execute",
  nextModeOnExecute: InputModeKind = "content-input",
): InputModeKind {
  state.activeOverlay = "none";
  const restored = reason === "escape" ? state.modeBeforeOverlay : nextModeOnExecute;
  state.mode = restored;
  return restored;
}

export function currentInputTarget(state: InputRouterState): InputTargetKind {
  if (state.activeOverlay !== "none") {
    return "overlay";
  }
  return state.mode === "koma-mode" || state.mode === "width-mode" ? "koma-mode" : "koma-content";
}

const codeToKeyName = new Map<string, string>([
  ["Escape", "esc"],
  ["Enter", "enter"],
  ["NumpadEnter", "enter"],
  ["Tab", "tab"],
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

const keyToKeyName = new Map<string, string>([
  ["escape", "esc"],
  ["enter", "enter"],
  ["tab", "tab"],
  [" ", "space"],
  ["backspace", "backspace"],
  ["delete", "delete"],
  ["insert", "insert"],
  ["arrowleft", "left"],
  ["arrowright", "right"],
  ["arrowup", "up"],
  ["arrowdown", "down"],
  ["home", "home"],
  ["end", "end"],
  ["pageup", "pageup"],
  ["pagedown", "pagedown"],
  [",", "comma"],
  [".", "period"],
  ["-", "minus"],
  ["=", "equals"],
  ["+", "plus"],
  [";", "semicolon"],
  ["'", "quote"],
  ["/", "slash"],
  ["\\", "backslash"],
  ["`", "backtick"],
  ["[", "lbracket"],
  ["]", "rbracket"],
  ["f1", "f1"],
  ["f2", "f2"],
  ["f3", "f3"],
  ["f4", "f4"],
  ["f5", "f5"],
  ["f6", "f6"],
  ["f7", "f7"],
  ["f8", "f8"],
  ["f9", "f9"],
  ["f10", "f10"],
  ["f11", "f11"],
  ["f12", "f12"],
]);

export function normalizeCodeName(code: string): string | null {
  if (code.startsWith("Key") && code.length === 4) {
    return code.slice(3).toLowerCase();
  }
  if (code.startsWith("Digit") && code.length === 6) {
    return code.slice(5);
  }
  if (code.startsWith("Numpad") && code.length === 7 && /[0-9]/.test(code[6] ?? "")) {
    return code.slice(6);
  }
  return codeToKeyName.get(code) ?? null;
}

export function buildChord(key: string, mods: KeyChordModifiers): string {
  if (!mods.ctrl && !mods.alt && !mods.meta && mods.shift && key === "slash") {
    return "?";
  }
  const parts: string[] = [];
  if (mods.ctrl) parts.push("ctrl");
  if (mods.alt) parts.push("alt");
  if (mods.shift) parts.push("shift");
  if (mods.meta) parts.push("cmd");
  parts.push(key);
  return parts.join("+");
}

function normalizeKeyName(ev: KeyEventLike): string | null {
  if (ev.code) {
    const mapped = normalizeCodeName(ev.code);
    if (mapped) return mapped;
  }
  const lower = ev.key.toLowerCase();
  if (/^[a-z0-9]$/.test(lower)) return lower;
  return keyToKeyName.get(lower) ?? null;
}

export function keyEventToChord(ev: KeyEventLike): string | null {
  const key = normalizeKeyName(ev);
  if (!key) return null;
  return buildChord(key, {
    ctrl: ev.ctrlKey,
    alt: ev.altKey,
    shift: ev.shiftKey,
    meta: ev.metaKey,
  });
}

export function resolveDesktopAction(action: DesktopAction): RoutedInputAction | null {
  switch (action) {
    case "focus-prev-koma":
      return { kind: "command", command: { op: "focus-relative-koma", delta: -1 } };
    case "focus-next-koma":
      return { kind: "command", command: { op: "focus-relative-koma", delta: 1 } };
    case "move-koma-left":
      return { kind: "command", command: { op: "move-focused-koma", delta: -1 } };
    case "move-koma-right":
      return { kind: "command", command: { op: "move-focused-koma", delta: 1 } };
    case "switch-sheet-prev":
      return { kind: "command", command: { op: "switch-sheet-relative", delta: -1, wrap: false } };
    case "switch-sheet-next":
      return { kind: "command", command: { op: "switch-sheet-relative", delta: 1, wrap: false } };
    case "switch-sheet-prev-wrap":
      return { kind: "command", command: { op: "switch-sheet-relative", delta: -1, wrap: true } };
    case "switch-sheet-next-wrap":
      return { kind: "command", command: { op: "switch-sheet-relative", delta: 1, wrap: true } };
    case "move-koma-sheet-prev":
      return { kind: "command", command: { op: "move-focused-koma-to-sheet", delta: -1 } };
    case "move-koma-sheet-next":
      return { kind: "command", command: { op: "move-focused-koma-to-sheet", delta: 1 } };
    case "move-sheet-up":
      return { kind: "command", command: { op: "move-current-sheet", delta: -1 } };
    case "move-sheet-down":
      return { kind: "command", command: { op: "move-current-sheet", delta: 1 } };
    case "switch-sheet-1":
    case "switch-sheet-2":
    case "switch-sheet-3":
    case "switch-sheet-4":
    case "switch-sheet-5":
    case "switch-sheet-6":
    case "switch-sheet-7":
    case "switch-sheet-8":
    case "switch-sheet-9":
      return {
        kind: "command",
        command: { op: "switch-sheet", index: Number(action.slice(-1)) - 1 },
      };
    case "apply-width-preset-1":
    case "apply-width-preset-2":
    case "apply-width-preset-3":
    case "apply-width-preset-4":
    case "apply-width-preset-5":
    case "apply-width-preset-6":
    case "apply-width-preset-7":
    case "apply-width-preset-8":
    case "apply-width-preset-9":
      return {
        kind: "command",
        command: { op: "apply-width-preset", index: Number(action.slice(-1)) - 1 },
      };
    case "palette":
    case "drawer":
    case "notifications":
    case "status":
    case "sheet-overlay":
    case "shortcuts":
      return { kind: "toggle-overlay", overlay: action };
    case "edit-focused-url":
      return { kind: "open-prompt", prompt: "edit-url" };
    case "rename-focused-koma":
      return { kind: "open-prompt", prompt: "rename-koma" };
    case "rename-current-sheet":
      return { kind: "open-prompt", prompt: "rename-sheet" };
    case "width-mode":
      return { kind: "command", command: { op: "set-input-mode", mode: "width-mode" } };
    case "center-focused-koma":
      return { kind: "center-focused-koma" };
    case "create-terminal":
      return { kind: "command", command: { op: "create-koma", kind: "terminal" } };
    case "close-focused-koma-focus-left":
      return { kind: "command", command: { op: "close-focused-koma", preferLeft: true } };
    case "add-sheet":
    case "duplicate-focused-koma":
    case "close-focused-koma":
    case "request-close-current-sheet":
    case "reopen-closed-koma":
    case "toggle-overview":
    case "exit-overview":
    case "toggle-maximize-focused-koma":
    case "stow-focused-to-drawer":
    case "toggle-input-mode":
    case "cycle-width-preset":
    case "toggle-vimium":
    case "history-back-focused-web":
    case "history-forward-focused-web":
    case "reload-focused-web":
    case "open-devtools":
    case "screenshot-focused-koma":
    case "copy-focused-koma-screenshot":
    case "copy-focused-koma-id":
    case "copy-current-sheet-id":
    case "reload-config":
    case "show-default-browser":
    case "set-default-browser":
    case "install-koma-skill":
      return { kind: "command", command: { op: action } };
    case "enter-content-input":
      return { kind: "command", command: { op: "set-input-mode", mode: "content-input" } };
    case "resize-koma-wider":
      return { kind: "command", command: { op: "resize-focused-koma", step: 1 } };
    case "resize-koma-narrower":
      return { kind: "command", command: { op: "resize-focused-koma", step: -1 } };
    case "overview-zoom-in":
      return { kind: "overview-zoom", delta: 1 };
    case "overview-zoom-out":
      return { kind: "overview-zoom", delta: -1 };
    case "overview-zoom-reset":
      return { kind: "overview-zoom", delta: 0 };
    case "content-zoom-in":
    case "content-zoom-out":
    case "content-zoom-reset":
    case "open-new-sheet-prompt":
    case "open-save-sheet-preset-prompt":
    case "open-private-workspace":
    case "new-profile":
    case "switch-profile":
      return null;
    default:
      return action satisfies never;
  }
}

function matchModeBinding(
  ev: KeyEventLike,
  bindings: readonly DesktopWorkspaceShortcut[] | undefined,
): RoutedInputAction | null {
  if (!bindings) return null;
  const chord = keyEventToChord(ev);
  if (!chord) return null;
  const matched = bindings.find((binding) => binding.chord === chord);
  if (!matched) return null;
  if (matched.input) {
    return { kind: "command", command: { op: "palette-open", target: matched.input } };
  }
  return matched.action ? resolveDesktopAction(matched.action) : null;
}

export function routeKeyInput(
  state: InputRouterState,
  ev: KeyEventLike,
  shortcuts?: ModeShortcutConfig,
): RoutedInputAction {
  if (isImeComposingEvent(state, ev)) {
    return { kind: "ignore-ime" };
  }

  if (state.activeOverlay !== "none") {
    if (ev.key === "Escape") {
      const restoreMode = closeOverlayState(state, "escape");
      return { kind: "close-overlay", restoreMode };
    }
    return { kind: "overlay-handled" };
  }

  if (state.mode === "width-mode") {
    return matchModeBinding(ev, shortcuts?.widthShortcuts) ?? { kind: "overlay-handled" };
  }
  if (state.mode === "overview") {
    return matchModeBinding(ev, shortcuts?.overviewShortcuts) ?? { kind: "overlay-handled" };
  }
  if (state.mode === "koma-mode") {
    return matchModeBinding(ev, shortcuts?.komaShortcuts) ?? { kind: "overlay-handled" };
  }

  return { kind: "forward-to-content" };
}
