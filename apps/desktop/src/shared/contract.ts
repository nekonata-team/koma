// Compatibility barrel while migrating modules to Feature-First paths.
// All native types are auto-generated in platform/generated/native.ts.
export type {
  JsDesktopCommandResult as DesktopCommandResult,
  JsDesktopConfigSnapshot as DesktopConfigSnapshot,
  JsDesktopConfirmCloseSheet as DesktopConfirmCloseSheet,
  JsDesktopIpcReply as DesktopIpcReply,
  JsDesktopKomaSnapshot as DesktopKomaSnapshot,
  JsDesktopPaletteCandidate as DesktopPaletteCandidate,
  JsDesktopSheetSnapshot as DesktopSheetSnapshot,
  JsDesktopStartOptions as DesktopStartOptions,
  JsDesktopStartResult as DesktopStartResult,
  JsDesktopTerminalIpcRequest as DesktopTerminalIpcRequest,
  JsDesktopTerminalLaunch as DesktopTerminalLaunch,
  JsDesktopWebIpcRequest as DesktopWebIpcRequest,
  JsKeyModifiers as KeyModifiers,
  JsMouseInput as TerminalMouseInput,
  JsOverlayState as OverlayState,
  JsSurfaceBounds as SurfaceBounds,
  JsTerminalEnvVar as TerminalEnvVar,
  JsTerminalFrame as TerminalFrame,
  JsTerminalPollResult as TerminalPollResult,
  JsTerminalProgramStatus as TerminalProgramStatus,
  JsTerminalSpawnOptions as TerminalSpawnOptions,
  JsDesktopWorkspaceSnapshot as DesktopWorkspaceSnapshot,
  NativeDesktopBridge,
  NativeTerminalBridge,
} from "../platform/generated/native.js";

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
  type OverviewVisibilityResult,
  type PieMenuCancelReason,
  type PieMenuNode,
  type PieMenuOpenPayload,
  type TerminalSurfaceAction,
} from "../platform/ipc.js";
