import type { KomaId } from "../shared/ids.js";
import type { TerminalCellMetrics } from "../features/sheet/layout.shared.js";
import type {
  DesktopCommandResult,
  DesktopInfo,
  DesktopPaletteCandidate,
  DesktopWorkspaceSnapshot,
  KeyModifiers,
  TerminalMouseInput,
  TerminalFrame,
  ValidateIdResult,
  PingResult,
} from "./generated/native.js";
import type { DesktopCommand, OverlayShortcut } from "../features/workspace/commands.shared.js";

export interface OverlaySnapshot extends DesktopWorkspaceSnapshot {
  failedWebUrls?: Record<string, string>;
}

export interface StripSnapshot extends DesktopWorkspaceSnapshot {
  webHeaders: Record<
    string,
    {
      loading: boolean;
      vimiumOff: boolean;
      failure?: { url: string; reason: string; canGoBack: boolean };
    }
  >;
}

export const DESKTOP_IPC_CHANNEL = "koma:desktop" as const;
export const PIE_MENU_IPC_CHANNEL = "koma:pie-menu" as const;
export const PROTOCOL_VERSION = 1 as const;
export const MAX_CANDIDATE_QUERY_LEN = 1024;
export const MAX_KOMA_WIDTH = 4096;

export type KeyActionKind = "press" | "repeat" | "release";

export type TerminalSurfaceAction =
  | { kind: "resize"; cols: number; rows: number; cellPxW: number; cellPxH: number }
  | { kind: "text"; text: string }
  | { kind: "drop-file"; path: string }
  | { kind: "key"; code: string; mods: KeyModifiers; action: KeyActionKind }
  | {
      kind: "mouse";
      input: TerminalMouseInput;
      taps: number;
      clientX?: number | undefined;
      clientY?: number | undefined;
    }
  | { kind: "scroll"; lines: number; x?: number | undefined; y?: number | undefined }
  | { kind: "pinch-zoom"; scale: number }
  | { kind: "select-all" | "copy" | "paste" };

export interface OverviewCapturedSnapshot {
  komaId: KomaId;
  dataUrl: string | null;
  revision: number;
  error?: string | undefined;
}

export type OverviewRevisions = Record<KomaId, number>;

export interface OverviewPrepareResult {
  transitionSeq: number;
  snapshots: Record<KomaId, OverviewCapturedSnapshot>;
  invalidatedIds: KomaId[];
}

export interface OverviewVisibilityResult {
  hidden: boolean;
  stale: boolean;
}

export interface WebPromptUI {
  requestId: number;
  kind: "alert" | "confirm" | "prompt" | "beforeunload" | "permission" | "external-url";
  origin: string;
  message: string;
  initial?: string | undefined;
}

export interface DownloadUI {
  kind: "download";
  id: string;
  filename: string;
  state: "progressing" | "completed" | "cancelled" | "interrupted";
  receivedBytes: number;
  totalBytes: number;
}

export type ToastUI =
  | { kind: "result"; id: string; message: string }
  | { kind: "notification"; id: string; message: string; notificationId: string }
  | DownloadUI;

export interface ToastStackUI {
  visible: ToastUI[];
  waiting: number;
}

export interface AuthPromptUI {
  requestId: number;
  host: string;
  port: number;
  realm: string;
  isProxy: boolean;
}

interface DisplayMediaSourceUI {
  id: string;
  name: string;
  kind: "screen" | "window";
  thumbnailDataUrl?: string | undefined;
}

export interface DisplayMediaPromptUI {
  requestId: number;
  origin: string;
  audioRequested: boolean;
  sources: DisplayMediaSourceUI[];
}

export interface OverlayStateUI {
  modal: boolean;
  overview: boolean;
  toastWidth: number;
  toastHeight: number;
}

interface DesktopInvokeMap {
  "get-info": { args: []; result: DesktopInfo };
  ping: { args: [message: string]; result: PingResult };
  "validate-profile-id": { args: [raw: string]; result: ValidateIdResult };
  "validate-koma-id": { args: [raw: string]; result: ValidateIdResult };
  "get-workspace": { args: []; result: OverlaySnapshot };
  "open-private-workspace": { args: []; result: string | undefined };
  "new-profile": { args: [raw: string]; result: string | undefined };
  "switch-profile": { args: [raw: string]; result: string | undefined };
  "palette-candidates": { args: [query: string]; result: DesktopPaletteCandidate[] };
  "profile-candidates": { args: [query: string]; result: DesktopPaletteCandidate[] };
  "execute-command": { args: [req: DesktopCommand]; result: DesktopCommandResult };
  "set-overlay": { args: [state: OverlayStateUI]; result: void };
  "terminal-surface": {
    args: [komaId: KomaId, action: TerminalSurfaceAction];
    result: "pointer" | void;
  };
  "prepare-overview": {
    args: [visibleKomaIds: KomaId[], transitionSeq: number, knownRevisions?: OverviewRevisions];
    result: OverviewPrepareResult;
  };
  "set-overview-native-hidden": {
    args: [hidden: boolean, transitionSeq: number];
    result: OverviewVisibilityResult;
  };
}

interface DesktopEventMap {
  "workspace-changed": [];
  "workspace-shortcut": [action: OverlayShortcut];
  "toast-stack": [stack: ToastStackUI];
  "web-prompt": [prompt: WebPromptUI | null];
  "auth-prompt": [prompt: AuthPromptUI | null];
  "auth-prompt-cancelled": [requestId: number];
  "display-media-prompt": [prompt: DisplayMediaPromptUI | null];
  "display-media-prompt-cancelled": [requestId: number];
  strip: [snapshot: StripSnapshot, width: number, mode: string];
  "overview-scroll": [x: number];
  "terminal-frame": [komaId: KomaId, frame: TerminalFrame];
  "terminal-screenshot-request": [requestId: number, frame: TerminalFrame];
}

interface DesktopSendMap {
  center: [];
  scroll: [delta: number];
  "web-menu": [komaId: KomaId];
  "resize-preview": [komaId: KomaId, width: number | null];
  "terminal-metrics": [metrics: TerminalCellMetrics];
}

type InvokeFn<K extends keyof DesktopInvokeMap> = (
  ...args: DesktopInvokeMap[K]["args"]
) => Promise<DesktopInvokeMap[K]["result"]>;

type EventListenerFn<K extends keyof DesktopEventMap> = (
  listener: (...args: DesktopEventMap[K]) => void,
) => () => void;

type VoidEventListenerFn<K extends keyof DesktopEventMap> = (
  listener: (...args: DesktopEventMap[K]) => void,
) => void;

type SendFn<K extends keyof DesktopSendMap> = (...args: DesktopSendMap[K]) => void;

export interface KomaDesktopApi {
  getInfo: InvokeFn<"get-info">;
  ping: InvokeFn<"ping">;
  validateProfileId: InvokeFn<"validate-profile-id">;
  validateKomaId: InvokeFn<"validate-koma-id">;
  getWorkspace: InvokeFn<"get-workspace">;
  onWorkspaceChanged: EventListenerFn<"workspace-changed">;
  onWorkspaceShortcut: EventListenerFn<"workspace-shortcut">;
  onWebPrompt: EventListenerFn<"web-prompt">;
  resolveWebPrompt(id: number, value: string | null): void;
  onToastStack: EventListenerFn<"toast-stack">;
  toastAction(id: string, action: "dismiss" | "cancel" | "reveal"): void;
  showToast(message: string): void;
  onAuthPrompt: EventListenerFn<"auth-prompt">;
  onAuthPromptCancelled: EventListenerFn<"auth-prompt-cancelled">;
  resolveAuthPrompt(
    requestId: number,
    credentials: { username: string; password: string } | null,
  ): Promise<void>;
  onDisplayMediaPrompt: EventListenerFn<"display-media-prompt">;
  onDisplayMediaPromptCancelled: EventListenerFn<"display-media-prompt-cancelled">;
  resolveDisplayMediaPrompt(
    requestId: number,
    selection: { sourceId: string; audio: boolean } | null,
  ): Promise<void>;
  setOverlay: InvokeFn<"set-overlay">;
  onStrip: VoidEventListenerFn<"strip">;
  centerFocused: SendFn<"center">;
  scrollStrip: SendFn<"scroll">;
  showWebMenu: SendFn<"web-menu">;
  previewResize: SendFn<"resize-preview">;
  onOverviewScroll: VoidEventListenerFn<"overview-scroll">;
  terminalSurface: InvokeFn<"terminal-surface">;
  reportTerminalMetrics: SendFn<"terminal-metrics">;
  onTerminalFrame: EventListenerFn<"terminal-frame">;
  onTerminalScreenshotRequest: EventListenerFn<"terminal-screenshot-request">;
  resolveTerminalScreenshot(requestId: number, result: { png?: Uint8Array; error?: string }): void;
  paletteCandidates(query: string, profiles?: boolean): Promise<DesktopPaletteCandidate[]>;
  openPrivateWorkspace: InvokeFn<"open-private-workspace">;
  openProfile(raw: string, create: boolean): Promise<string | undefined>;
  executeCommand: InvokeFn<"execute-command">;
  prepareOverview: InvokeFn<"prepare-overview">;
  setOverviewNativeHidden: InvokeFn<"set-overview-native-hidden">;
}

export interface PieMenuNode {
  key: string;
  label: string;
  enabled: boolean;
  children?: PieMenuNode[];
}

export interface PieMenuOpenPayload {
  requestId: number;
  komaId: KomaId;
  anchorX: number;
  anchorY: number;
  viewportWidth: number;
  viewportHeight: number;
  nodes: PieMenuNode[];
}

export type PieMenuCancelReason = "escape" | "outside" | "hub" | "blur";

export interface KomaPieMenuApi {
  onOpen(listener: (payload: PieMenuOpenPayload) => void): () => void;
  onClose(listener: () => void): () => void;
  pick(requestId: number, keyPath: string): Promise<void>;
  cancel(requestId: number, reason: PieMenuCancelReason): Promise<void>;
}

interface SenderFrameLike {
  url: string;
}

export interface IpcSenderEventLike {
  sender: unknown;
  senderFrame: SenderFrameLike | null;
}

export interface MainWebContentsLike {
  mainFrame: SenderFrameLike;
}

export const WEB_CONTENT_PREFERENCES = {
  sandbox: true,
  contextIsolation: true,
  nodeIntegration: false,
  webSecurity: true,
} as const;

export function isTrustedIpcSender(
  event: IpcSenderEventLike,
  mainWebContents: MainWebContentsLike,
  expectedUiUrl: string,
): boolean {
  if (event.sender !== mainWebContents) {
    return false;
  }
  if (event.senderFrame === null || event.senderFrame !== mainWebContents.mainFrame) {
    return false;
  }
  return event.senderFrame.url === expectedUiUrl;
}

export type ValidatedIpcRequest =
  | { op: "get-info" }
  | { op: "ping"; message: string }
  | { op: "validate-profile-id"; raw: string }
  | { op: "validate-koma-id"; raw: KomaId }
  | { op: "get-workspace" }
  | { op: "open-private-workspace" }
  | { op: "new-profile"; raw: string }
  | { op: "switch-profile"; raw: string }
  | { op: "palette-candidates"; query: string }
  | { op: "profile-candidates"; query: string }
  | { op: "execute-command"; req: DesktopCommand }
  | {
      op: "prepare-overview";
      visibleKomaIds: KomaId[];
      transitionSeq: number;
      knownRevisions?: OverviewRevisions;
    }
  | { op: "set-overview-native-hidden"; hidden: boolean; transitionSeq: number }
  | { op: "set-overlay"; state: OverlayStateUI }
  | { op: "terminal-surface"; komaId: KomaId; action: TerminalSurfaceAction };
