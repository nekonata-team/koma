// Compatibility barrel while migrating modules to Feature-First paths.
// All native types are auto-generated in platform/generated/native.ts.
export type {
  DesktopAction,
  DesktopCommandResult,
  DesktopConfigSnapshot,
  DesktopConfirmCloseSheet,
  DesktopIpcReply,
  DesktopKomaSnapshot,
  DesktopPaletteCandidate,
  DesktopSheetSnapshot,
  DesktopStartOptions,
  DesktopStartResult,
  DesktopTerminalIpcRequest,
  DesktopTerminalLaunch,
  DesktopWebIpcRequest,
  DesktopWorkspaceShortcut,
  DesktopWorkspaceSnapshot,
  KeyModifiers,
  TerminalMouseInput,
  OverlayState,
  SurfaceBounds,
  TerminalEnvVar,
  TerminalFrame,
  TerminalPollResult,
  TerminalProgramStatus,
  TerminalSpawnOptions,
  NativeDesktopBridge,
  NativeTerminalBridge,
} from "../platform/generated/native.js";

export { KomaId, SheetId } from "./ids.js";

export type CenterFocusedMode = "never" | "on-overflow" | "always";

export {
  INSTALL_KOMA_SKILL_COMMAND,
  isHostAction,
  toNativeCommandRequest,
  type DesktopCommand as DesktopCommandRequest,
  type ModeShortcutBinding,
  type WorkspaceShortcut,
  type WorkspaceShortcutBinding,
} from "../features/workspace/commands.shared.js";

export {
  DESKTOP_IPC_CHANNEL,
  MAX_KOMA_WIDTH,
  PIE_MENU_IPC_CHANNEL,
  PROTOCOL_VERSION,
  WEB_CONTENT_PREFERENCES,
  isTrustedIpcSender,
  validateIpcRequest,
  type IpcSenderEventLike,
  type KeyActionKind,
  type KomaDesktopApi,
  type KomaPieMenuApi,
  type MainWebContentsLike,
  type OverlayStateUI,
  type OverviewCapturedSnapshot,
  type OverviewPrepareResult,
  type OverviewRevisions,
  type OverviewVisibilityResult,
  type PieMenuCancelReason,
  type PieMenuNode,
  type PieMenuOpenPayload,
  type TerminalSurfaceAction,
} from "../platform/ipc.js";
