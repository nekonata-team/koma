import { isObjectRecord } from "../../shared/record.js";
import { KomaId, SheetId } from "../../shared/ids.js";
import type {
  DesktopCommand as NativeWorkspaceCommand,
  DesktopInputMode as InputMode,
  DesktopKomaKind as KomaKind,
  DesktopProgramStatusKind as ProgramStatusKindInput,
  DesktopProgramStatusStateInput as ProgramStatusStateInput,
} from "../../platform/generated/native.js";

/**
 * Commands executed by Rust (`koma-app` via `executeDesktopCommand`),
 * generated directly from `koma_app::profile::DesktopCommand`, with client-only `reveal`
 * on `focus-koma` and Main-resolved `usableWidth` on `resize-focused-koma`.
 */
export type WorkspaceCommand =
  | Exclude<NativeWorkspaceCommand, { op: "focus-koma" } | { op: "resize-focused-koma" }>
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

type ModeShortcutAction =
  | "focus-prev-koma"
  | "focus-next-koma"
  | "move-koma-left"
  | "move-koma-right"
  | "switch-sheet-prev"
  | "switch-sheet-next"
  | "switch-sheet-prev-wrap"
  | "switch-sheet-next-wrap"
  | "move-koma-sheet-prev"
  | "move-koma-sheet-next"
  | "switch-sheet-1"
  | "switch-sheet-2"
  | "switch-sheet-3"
  | "switch-sheet-4"
  | "switch-sheet-5"
  | "switch-sheet-6"
  | "switch-sheet-7"
  | "switch-sheet-8"
  | "switch-sheet-9"
  | "palette"
  | "add-sheet"
  | "duplicate-focused-koma"
  | "close-focused-koma"
  | "close-focused-koma-focus-left"
  | "request-close-current-sheet"
  | "reopen-closed-koma"
  | "toggle-overview"
  | "exit-overview"
  | "toggle-maximize-focused-koma"
  | "resize-koma-wider"
  | "resize-koma-narrower"
  | "drawer"
  | "stow-focused-to-drawer"
  | "notifications"
  | "status"
  | "sheet-overlay"
  | "enter-content-input"
  | "toggle-input-mode"
  | "overview-zoom-in"
  | "overview-zoom-out"
  | "overview-zoom-reset"
  | "edit-focused-url"
  | "rename-focused-koma"
  | "rename-current-sheet"
  | "width-mode"
  | "center-focused-koma"
  | "toggle-vimium"
  | "history-back-focused-web"
  | "history-forward-focused-web"
  | "reload-focused-web"
  | "open-devtools"
  | "screenshot-focused-koma"
  | "copy-focused-koma-screenshot"
  | "copy-focused-koma-id"
  | "copy-current-sheet-id"
  | "shortcuts"
  | "cycle-width-preset"
  | "create-terminal"
  | "reload-config";

export type WorkspaceShortcut =
  | "toggle-overview"
  | "palette"
  | "toggle-input-mode"
  | "sheet-overlay"
  | "create-terminal"
  | "close-focused-koma"
  | "request-close-current-sheet"
  | "reload-focused-web"
  | "history-back-focused-web"
  | "history-forward-focused-web"
  | "content-zoom-in"
  | "content-zoom-out"
  | "content-zoom-reset"
  | "open-devtools"
  | ModeShortcutAction;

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

export interface WorkspaceShortcutBinding {
  chord: string;
  action: WorkspaceShortcut;
}

export interface ModeShortcutBinding {
  chord: string;
  action: ModeShortcutAction;
}

const optStr = (v: unknown, name: string): string | undefined => {
  if (v === undefined) return undefined;
  if (typeof v !== "string") throw new Error(`${name} must be a string`);
  return v;
};

const reqStr = (v: unknown, name: string): string => {
  if (typeof v !== "string") throw new Error(`${name} must be a string`);
  return v;
};

const optKomaId = (v: unknown, name: string): KomaId | undefined => {
  const s = optStr(v, name);
  return s === undefined ? undefined : KomaId(s);
};

const reqKomaId = (v: unknown, name: string): KomaId => KomaId(reqStr(v, name));

const optSheetId = (v: unknown, name: string): SheetId | undefined => {
  const s = optStr(v, name);
  return s === undefined ? undefined : SheetId(s);
};

const reqSheetId = (v: unknown, name: string): SheetId => SheetId(reqStr(v, name));

const optNum = (v: unknown, name: string): number | undefined => {
  if (v === undefined) return undefined;
  if (typeof v !== "number" || !Number.isFinite(v)) throw new Error(`${name} must be a number`);
  return v;
};

const reqNum = (v: unknown, name: string): number => {
  if (typeof v !== "number" || !Number.isFinite(v)) throw new Error(`${name} must be a number`);
  return v;
};

const optBool = (v: unknown, name: string): boolean | undefined => {
  if (v === undefined) return undefined;
  if (typeof v !== "boolean") throw new Error(`${name} must be a boolean`);
  return v;
};

const isInputMode = (v: unknown): v is InputMode =>
  v === "content-input" || v === "koma-mode" || v === "width-mode" || v === "overview";

const isKomaKind = (v: unknown): v is KomaKind => v === "terminal" || v === "web";

const isStatusState = (v: unknown): v is ProgramStatusStateInput =>
  v === "idle" ||
  v === "working" ||
  v === "blocked" ||
  v === "done" ||
  v === "error" ||
  v === "clear";

const isStatusKind = (v: unknown): v is ProgramStatusKindInput =>
  v === "none" || v === "permission" || v === "question" || v === "auth";

export function parseDesktopCommand(r: unknown): DesktopCommand {
  if (!isObjectRecord(r)) {
    throw new Error("execute-command expects 1 request object");
  }
  if (typeof r.op !== "string" || r.op.trim().length === 0) {
    throw new Error("execute-command request requires non-empty op");
  }

  switch (r.op) {
    // Host actions
    case "retry-web-load":
    case "back-from-web-error":
      return { op: r.op, komaId: reqKomaId(r.komaId, "komaId") };
    case "reload-focused-web":
    case "history-back-focused-web":
    case "history-forward-focused-web":
    case "open-devtools":
    case "toggle-vimium":
    case "screenshot-focused-koma":
    case "copy-focused-koma-screenshot":
    case "copy-focused-koma-id":
    case "copy-current-sheet-id":
    case "show-default-browser":
    case "set-default-browser":
    case "install-koma-skill":
      return { op: r.op };
    case "navigate-focused-web":
      return { op: r.op, target: reqStr(r.target, "target") };

    // Parameterless workspace commands
    case "reload-config":
    case "toggle-input-mode":
    case "stow-focused-to-drawer":
    case "duplicate-focused-koma":
    case "restore-drawer-item":
    case "add-sheet":
    case "request-close-current-sheet":
    case "close-current-sheet":
    case "toggle-maximize-focused-koma":
    case "cycle-width-preset":
    case "reopen-closed-koma":
    case "toggle-overview":
      return { op: r.op };

    // Parameterized workspace commands
    case "update-terminal-cwd":
      return {
        op: r.op,
        komaId: reqKomaId(r.komaId, "komaId"),
        target: reqStr(r.target, "target"),
      };
    case "update-terminal-title":
      return { op: r.op, komaId: reqKomaId(r.komaId, "komaId"), label: reqStr(r.label, "label") };
    case "move-koma":
      return {
        op: r.op,
        komaId: reqKomaId(r.komaId, "komaId"),
        targetSheetId: optSheetId(r.targetSheetId, "targetSheetId"),
        targetIndex: reqNum(r.targetIndex, "targetIndex"),
      };
    case "exit-overview":
      return {
        op: r.op,
        sheetId: optSheetId(r.sheetId, "sheetId"),
        index: optNum(r.index, "index"),
        komaId: optKomaId(r.komaId, "komaId"),
      };
    case "palette-open":
      return { op: r.op, target: reqStr(r.target, "target") };
    case "set-input-mode": {
      if (!isInputMode(r.mode)) throw new Error("set-input-mode requires valid mode");
      return { op: r.op, mode: r.mode };
    }
    case "move-focused-koma":
    case "move-focused-koma-to-sheet":
    case "move-current-sheet":
    case "focus-relative-koma":
      return { op: r.op, delta: reqNum(r.delta, "delta") };
    case "place-drawer-item":
    case "discard-drawer-item":
    case "clear-completed-status":
    case "clear-active-status":
      return { op: r.op, komaId: optKomaId(r.komaId, "komaId") };
    case "push-notification":
      return {
        op: r.op,
        komaId: optKomaId(r.komaId, "komaId"),
        label: optStr(r.label, "label"),
        target: optStr(r.target, "target"),
      };
    case "mark-notification-read":
      return {
        op: r.op,
        notificationId: reqStr(r.notificationId, "notificationId"),
        unread: optBool(r.unread, "unread"),
      };
    case "focus-notification-source":
      return { op: r.op, notificationId: optStr(r.notificationId, "notificationId") };
    case "apply-program-status": {
      if (!isStatusState(r.statusState)) {
        throw new Error("apply-program-status requires valid statusState");
      }
      if (r.statusKind !== undefined && !isStatusKind(r.statusKind)) {
        throw new Error("apply-program-status requires valid statusKind");
      }
      return {
        op: r.op,
        komaId: reqKomaId(r.komaId, "komaId"),
        statusId: optStr(r.statusId, "statusId"),
        statusState: r.statusState,
        statusKind: r.statusKind,
        statusProgress: optNum(r.statusProgress, "statusProgress"),
        statusApp: optStr(r.statusApp, "statusApp"),
        statusTitle: optStr(r.statusTitle, "statusTitle"),
        statusMessage: optStr(r.statusMessage, "statusMessage"),
      };
    }
    case "focus-status-source":
      return {
        op: r.op,
        komaId: optKomaId(r.komaId, "komaId"),
        index: optNum(r.index, "index"),
      };
    case "switch-sheet":
    case "apply-width-preset":
      return { op: r.op, index: reqNum(r.index, "index") };
    case "switch-sheet-relative":
      return { op: r.op, delta: reqNum(r.delta, "delta"), wrap: optBool(r.wrap, "wrap") };
    case "add-named-sheet":
      return { op: r.op, label: reqStr(r.label, "label"), focus: optBool(r.focus, "focus") };
    case "rename-sheet":
      return { op: r.op, sheetId: reqSheetId(r.sheetId, "sheetId"), name: reqStr(r.name, "name") };
    case "close-sheet":
      return {
        op: r.op,
        sheetId: reqSheetId(r.sheetId, "sheetId"),
        force: optBool(r.force, "force"),
      };
    case "save-sheet-preset":
    case "apply-sheet-preset":
      return { op: r.op, name: reqStr(r.name, "name") };
    case "focus-koma":
      return {
        op: r.op,
        komaId: reqKomaId(r.komaId, "komaId"),
        ...(r.reveal !== undefined ? { reveal: optBool(r.reveal, "reveal") } : {}),
      };
    case "set-koma-width":
      return { op: r.op, komaId: reqKomaId(r.komaId, "komaId"), width: reqNum(r.width, "width") };
    case "resize-focused-koma":
      return {
        op: r.op,
        step: reqNum(r.step, "step"),
      };
    case "create-koma": {
      if (r.kind !== undefined && !isKomaKind(r.kind)) {
        throw new Error("create-koma kind must be terminal or web");
      }
      return {
        op: r.op,
        kind: r.kind,
        target: optStr(r.target, "target"),
        label: optStr(r.label, "label"),
        komaId: optKomaId(r.komaId, "komaId"),
        focus: optBool(r.focus, "focus"),
      };
    }
    case "close-koma":
      return {
        op: r.op,
        komaId: reqKomaId(r.komaId, "komaId"),
        preferLeft: optBool(r.preferLeft, "preferLeft"),
      };
    case "rename-koma":
      return { op: r.op, komaId: reqKomaId(r.komaId, "komaId"), name: reqStr(r.name, "name") };
    case "set-web-vimium-override":
      return {
        op: r.op,
        komaId: reqKomaId(r.komaId, "komaId"),
        vimiumOverride: optBool(r.vimiumOverride, "vimiumOverride"),
      };
    case "close-focused-koma":
      return { op: r.op, preferLeft: optBool(r.preferLeft, "preferLeft") };
    default:
      throw new Error(`Unknown desktop command: ${r.op}`);
  }
}
