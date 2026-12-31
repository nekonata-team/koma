import type { KomaId, SheetId } from "../../shared/ids.js";
import type {
  DesktopAction,
  DesktopCommand as NativeWorkspaceCommand,
  DesktopWorkspaceShortcut,
} from "../../platform/generated/native.js";

/**
 * Commands executed by Rust (`koma-app` via `executeDesktopCommand`),
 * generated directly from `koma_desktop::desktop_types::DesktopCommand`, with client-only `reveal`
 * on `focus-koma` and Main-resolved `usableWidth` on `resize-focused-koma`.
 */
export type WorkspaceCommand =
  | Exclude<NativeWorkspaceCommand, { op: "focus-koma" | "resize-focused-koma" | "close-sheet" }>
  | { op: "close-sheet"; sheetId: SheetId; komaIds: KomaId[] }
  | { op: "focus-koma"; komaId: KomaId; reveal?: boolean | undefined }
  | { op: "resize-focused-koma"; step: number };

/**
 * Commands executed by the Electron Main host (WebContents, Clipboard, OS integrations).
 */
export type HostAction =
  | { op: "retry-web-load" | "back-from-web-error"; komaId: KomaId }
  | { op: "reload-focused-web" }
  | { op: "history-back-focused-web" }
  | { op: "history-forward-focused-web" }
  | { op: "open-devtools" }
  | { op: "toggle-vimium" }
  | { op: "navigate-focused-web"; target: string }
  | { op: "screenshot-focused-koma" }
  | { op: "copy-focused-koma-screenshot" }
  | { op: "copy-focused-koma-id" }
  | { op: "copy-current-sheet-id" }
  | { op: "show-default-browser" }
  | { op: "set-default-browser" }
  | { op: "install-koma-skill" };

export type DesktopCommand = WorkspaceCommand | HostAction;

const HOST_ACTION_OPS: ReadonlySet<string> = new Set([
  "retry-web-load",
  "back-from-web-error",
  "reload-focused-web",
  "history-back-focused-web",
  "history-forward-focused-web",
  "open-devtools",
  "toggle-vimium",
  "navigate-focused-web",
  "screenshot-focused-koma",
  "copy-focused-koma-screenshot",
  "copy-focused-koma-id",
  "copy-current-sheet-id",
  "show-default-browser",
  "set-default-browser",
  "install-koma-skill",
] satisfies HostAction["op"][]);

export const INSTALL_KOMA_SKILL_COMMAND =
  "npx --yes skills@latest add nekonata-team/koma --skill koma --global";

export function isHostAction(cmd: DesktopCommand): cmd is HostAction {
  return HOST_ACTION_OPS.has(cmd.op);
}

export function toNativeCommandRequest(
  cmd: WorkspaceCommand,
  usableWidth = 1200,
): NativeWorkspaceCommand {
  if (cmd.op === "close-sheet") {
    return { op: cmd.op, sheetId: cmd.sheetId, force: true };
  }
  if (cmd.op === "focus-koma" && "reveal" in cmd) {
    return { op: cmd.op, komaId: cmd.komaId };
  }
  if (cmd.op === "resize-focused-koma") {
    return { op: cmd.op, step: cmd.step, usableWidth };
  }
  return cmd;
}

export type OverlayKind =
  | "none"
  | "palette"
  | "drawer"
  | "notifications"
  | "status"
  | "sheet-overlay"
  | "shortcuts";

type PromptKind = "edit-url" | "rename-koma" | "rename-sheet";

/**
 * UI-only actions handled inside the Overlay renderer without mutating Rust state directly.
 */
export type UiAction =
  | { kind: "toggle-overlay"; overlay: Exclude<OverlayKind, "none"> }
  | { kind: "open-prompt"; prompt: PromptKind }
  | { kind: "center-focused-koma" }
  | { kind: "overview-zoom"; delta: 1 | -1 | 0 };

type NonMenuAction =
  | "apply-width-preset-1"
  | "apply-width-preset-2"
  | "apply-width-preset-3"
  | "apply-width-preset-4"
  | "apply-width-preset-5"
  | "apply-width-preset-6"
  | "apply-width-preset-7"
  | "apply-width-preset-8"
  | "apply-width-preset-9"
  | "open-new-sheet-prompt"
  | "open-save-sheet-preset-prompt"
  | "open-private-workspace"
  | "new-profile"
  | "switch-profile"
  | "show-default-browser"
  | "set-default-browser"
  | "install-koma-skill"
  | "move-sheet-up"
  | "move-sheet-down";

export type WorkspaceShortcut = Exclude<DesktopAction, NonMenuAction>;

export type OverlayShortcut =
  | "toggle-overview"
  | "palette"
  | "toggle-input-mode"
  | "sheet-overlay"
  | "drawer"
  | "notifications"
  | "status"
  | "shortcuts"
  | "request-close-current-sheet"
  | "edit-focused-url"
  | "open-focused-url"
  | "open-url-in-new-koma"
  | "rename-focused-koma"
  | "rename-current-sheet"
  | "center-focused-koma"
  | "overview-zoom-in"
  | "overview-zoom-out"
  | "overview-zoom-reset"
  | "screenshot-focused-koma"
  | "copy-focused-koma-screenshot";

export type WorkspaceShortcutBinding = DesktopWorkspaceShortcut;
export type ModeShortcutBinding = DesktopWorkspaceShortcut;
