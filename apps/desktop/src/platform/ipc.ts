import { isObjectRecord } from "../shared/record.js";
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
import {
  parseDesktopCommand,
  type DesktopCommand,
  type OverlayShortcut,
} from "../features/workspace/commands.shared.js";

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
const MAX_PING_LEN = 1024;
export const MAX_CANDIDATE_QUERY_LEN = 1024;
const MAX_PROFILE_ID_LEN = 64;
const MAX_KOMA_ID_LEN = 64;
export const MAX_KOMA_WIDTH = 4096;

const KOMA_ID_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/;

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
  komaId: string;
  dataUrl: string | null;
  revision: number;
  error?: string | undefined;
}

export interface OverviewPrepareResult {
  transitionSeq: number;
  snapshots: Record<string, OverviewCapturedSnapshot>;
  invalidatedIds: string[];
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
    args: [komaId: string, action: TerminalSurfaceAction];
    result: "pointer" | void;
  };
  "prepare-overview": {
    args: [
      visibleKomaIds: string[],
      transitionSeq: number,
      knownRevisions?: Record<string, number>,
    ];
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
  "terminal-frame": [komaId: string, frame: TerminalFrame];
}

interface DesktopSendMap {
  center: [];
  scroll: [delta: number];
  "web-menu": [komaId: string];
  "resize-preview": [komaId: string, width: number | null];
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
  onTerminalFrame: EventListenerFn<"terminal-frame">;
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
  komaId: string;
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
  | { op: "validate-koma-id"; raw: string }
  | { op: "get-workspace" }
  | { op: "open-private-workspace" }
  | { op: "new-profile"; raw: string }
  | { op: "switch-profile"; raw: string }
  | { op: "palette-candidates"; query: string }
  | { op: "profile-candidates"; query: string }
  | { op: "execute-command"; req: DesktopCommand }
  | {
      op: "prepare-overview";
      visibleKomaIds: string[];
      transitionSeq: number;
      knownRevisions?: Record<string, number>;
    }
  | { op: "set-overview-native-hidden"; hidden: boolean; transitionSeq: number }
  | { op: "set-overlay"; state: OverlayStateUI }
  | { op: "terminal-surface"; komaId: string; action: TerminalSurfaceAction };

function isIntInRange(n: unknown, min: number, max: number): n is number {
  return typeof n === "number" && Number.isInteger(n) && n >= min && n <= max;
}

function isKeyModifiers(raw: unknown): raw is KeyModifiers {
  if (!isObjectRecord(raw)) return false;
  return (
    typeof raw.shift === "boolean" &&
    typeof raw.control === "boolean" &&
    typeof raw.alt === "boolean" &&
    typeof raw.logo === "boolean"
  );
}

function validateTerminalSurfaceAction(a: unknown): TerminalSurfaceAction {
  if (!isObjectRecord(a)) throw new Error("Invalid terminal surface action");
  switch (a.kind) {
    case "resize":
      if (
        isIntInRange(a.cols, 1, 512) &&
        isIntInRange(a.rows, 1, 256) &&
        isIntInRange(a.cellPxW, 1, 256) &&
        isIntInRange(a.cellPxH, 1, 256)
      ) {
        return {
          kind: "resize",
          cols: a.cols,
          rows: a.rows,
          cellPxW: a.cellPxW,
          cellPxH: a.cellPxH,
        };
      }
      throw new Error("Invalid terminal grid");
    case "drop-file":
      if (
        typeof a.path === "string" &&
        a.path.length > 0 &&
        a.path.length <= 4096 &&
        !/\p{Cc}/u.test(a.path)
      ) {
        return { kind: "drop-file", path: a.path };
      }
      throw new Error("Invalid dropped file path");
    case "text":
      if (typeof a.text === "string" && a.text.length > 0 && a.text.length <= 65536) {
        return { kind: "text", text: a.text };
      }
      throw new Error("Invalid terminal input");
    case "key":
      if (
        typeof a.code === "string" &&
        /^[a-z0-9]{1,32}$/i.test(a.code) &&
        (a.action === "press" || a.action === "repeat" || a.action === "release") &&
        isKeyModifiers(a.mods)
      ) {
        return { kind: "key", code: a.code, mods: a.mods, action: a.action };
      }
      throw new Error("Invalid terminal key");
    case "mouse": {
      const m = a.input;
      if (
        isObjectRecord(m) &&
        isIntInRange(m.x, 0, 16384) &&
        isIntInRange(m.y, 0, 16384) &&
        isIntInRange(m.widthPx, 1, 16384) &&
        isIntInRange(m.heightPx, 1, 16384) &&
        isIntInRange(m.cellWidthPx, 1, 256) &&
        isIntInRange(m.cellHeightPx, 1, 256) &&
        (m.action === "press" || m.action === "release" || m.action === "motion") &&
        (m.button === undefined ||
          m.button === "left" ||
          m.button === "middle" ||
          m.button === "right") &&
        typeof m.anyButtonPressed === "boolean" &&
        isKeyModifiers(m.mods) &&
        isIntInRange(a.taps, 1, 3) &&
        (a.clientX === undefined ||
          (typeof a.clientX === "number" && Number.isFinite(a.clientX))) &&
        (a.clientY === undefined || (typeof a.clientY === "number" && Number.isFinite(a.clientY)))
      ) {
        return {
          kind: "mouse",
          input: {
            x: m.x,
            y: m.y,
            widthPx: m.widthPx,
            heightPx: m.heightPx,
            cellWidthPx: m.cellWidthPx,
            cellHeightPx: m.cellHeightPx,
            action: m.action,
            button: m.button,
            mods: m.mods,
            anyButtonPressed: m.anyButtonPressed,
          },
          taps: a.taps,
          ...(typeof a.clientX === "number" ? { clientX: a.clientX } : {}),
          ...(typeof a.clientY === "number" ? { clientY: a.clientY } : {}),
        };
      }
      throw new Error("Invalid terminal pointer input");
    }
    case "scroll":
      if (
        isIntInRange(a.lines, -100, 100) &&
        (a.x === undefined || isIntInRange(a.x, 0, 16384)) &&
        (a.y === undefined || isIntInRange(a.y, 0, 16384))
      ) {
        return {
          kind: "scroll",
          lines: a.lines,
          ...(a.x !== undefined ? { x: a.x } : {}),
          ...(a.y !== undefined ? { y: a.y } : {}),
        };
      }
      throw new Error("Invalid terminal scroll");
    case "pinch-zoom":
      if (typeof a.scale === "number" && Number.isFinite(a.scale) && a.scale > 0 && a.scale <= 10) {
        return { kind: "pinch-zoom", scale: a.scale };
      }
      throw new Error("Invalid terminal zoom scale");
    case "select-all":
    case "copy":
    case "paste":
      return { kind: a.kind };
    default:
      throw new Error("Unknown terminal surface action");
  }
}

export function validateIpcRequest(op: unknown, args: unknown[]): ValidatedIpcRequest {
  if (typeof op !== "string") {
    throw new Error("IPC operation must be a string");
  }
  switch (op) {
    case "get-info": {
      if (args.length !== 0) throw new Error("get-info expects 0 arguments");
      return { op };
    }
    case "ping": {
      if (args.length !== 1 || typeof args[0] !== "string") {
        throw new Error("ping expects 1 string argument");
      }
      const message = args[0];
      if (message.length === 0 || message.length > MAX_PING_LEN) {
        throw new Error(`ping message length must be 1..=${MAX_PING_LEN}`);
      }
      return { op, message };
    }
    case "validate-profile-id":
    case "new-profile":
    case "switch-profile": {
      if (args.length !== 1 || typeof args[0] !== "string") {
        throw new Error(`${op} expects 1 string argument`);
      }
      const raw = args[0];
      if (raw.trim().length === 0 || raw.length > MAX_PROFILE_ID_LEN) {
        throw new Error(`profile id length must be 1..=${MAX_PROFILE_ID_LEN}`);
      }
      return { op, raw };
    }
    case "validate-koma-id": {
      if (args.length !== 1 || typeof args[0] !== "string") {
        throw new Error("validate-koma-id expects 1 string argument");
      }
      const raw = args[0].trim();
      if (raw.length === 0 || raw.length > MAX_KOMA_ID_LEN || !KOMA_ID_PATTERN.test(raw)) {
        throw new Error("invalid KomaId format");
      }
      return { op, raw };
    }
    case "get-workspace":
    case "open-private-workspace": {
      if (args.length !== 0) throw new Error(`${op} expects 0 arguments`);
      return { op };
    }
    case "palette-candidates":
    case "profile-candidates": {
      if (args.length !== 1 || typeof args[0] !== "string") {
        throw new Error(`${op} expects 1 string argument`);
      }
      if (args[0].length > MAX_CANDIDATE_QUERY_LEN) {
        throw new Error(`${op} query length must be <=${MAX_CANDIDATE_QUERY_LEN}`);
      }
      return { op, query: args[0] };
    }
    case "execute-command": {
      if (args.length !== 1) throw new Error("execute-command expects 1 request object");
      return { op, req: parseDesktopCommand(args[0]) };
    }
    case "prepare-overview": {
      if (
        (args.length !== 2 && args.length !== 3) ||
        !Array.isArray(args[0]) ||
        typeof args[1] !== "number"
      ) {
        throw new Error(
          "prepare-overview expects (visibleKomaIds: string[], transitionSeq: number, knownRevisions?: Record<string, number>)",
        );
      }
      if (!Number.isInteger(args[1]) || args[1] < 0) {
        throw new Error("prepare-overview transitionSeq must be a non-negative integer");
      }
      if (args[0].length > 64) {
        throw new Error("prepare-overview visibleKomaIds exceeds limit");
      }
      const visibleKomaIds: string[] = [];
      for (const item of args[0]) {
        if (typeof item !== "string") {
          throw new Error("prepare-overview visibleKomaIds must contain strings");
        }
        const trimmed = item.trim();
        if (
          trimmed.length === 0 ||
          trimmed.length > MAX_KOMA_ID_LEN ||
          !KOMA_ID_PATTERN.test(trimmed)
        ) {
          throw new Error("invalid KomaId format in prepare-overview");
        }
        visibleKomaIds.push(trimmed);
      }
      let knownRevisions: Record<string, number> | undefined;
      if (args.length === 3 && args[2] !== undefined) {
        if (!isObjectRecord(args[2])) {
          throw new Error("prepare-overview knownRevisions must be a plain object");
        }
        const entries = Object.entries(args[2]);
        if (entries.length > 4096) {
          throw new Error("prepare-overview knownRevisions exceeds limit");
        }
        knownRevisions = {};
        for (const [rawId, rawRev] of entries) {
          if (
            rawId.length === 0 ||
            rawId.length > MAX_KOMA_ID_LEN ||
            !KOMA_ID_PATTERN.test(rawId)
          ) {
            throw new Error("invalid KomaId format in prepare-overview knownRevisions");
          }
          if (typeof rawRev !== "number" || !Number.isInteger(rawRev) || rawRev < 0) {
            throw new Error("prepare-overview knownRevisions values must be non-negative integers");
          }
          knownRevisions[rawId] = rawRev;
        }
      }
      return knownRevisions
        ? { op, visibleKomaIds, transitionSeq: args[1], knownRevisions }
        : { op, visibleKomaIds, transitionSeq: args[1] };
    }
    case "terminal-surface": {
      if (args.length !== 2) throw new Error("terminal-surface expects a Koma ID and an action");
      const id = validateIpcRequest("validate-koma-id", [args[0]]);
      if (id.op !== "validate-koma-id") throw new Error("Invalid terminal Koma ID");
      return { op, komaId: id.raw, action: validateTerminalSurfaceAction(args[1]) };
    }
    case "set-overlay": {
      const state = args[0];
      if (
        args.length !== 1 ||
        !isObjectRecord(state) ||
        typeof state.modal !== "boolean" ||
        typeof state.overview !== "boolean" ||
        !isIntInRange(state.toastWidth, 0, 16384) ||
        !isIntInRange(state.toastHeight, 0, 16384)
      ) {
        throw new Error("Invalid overlay state");
      }
      return {
        op,
        state: {
          modal: state.modal,
          overview: state.overview,
          toastWidth: state.toastWidth,
          toastHeight: state.toastHeight,
        },
      };
    }
    case "set-overview-native-hidden": {
      if (args.length !== 2 || typeof args[0] !== "boolean" || typeof args[1] !== "number") {
        throw new Error(
          "set-overview-native-hidden expects (hidden: boolean, transitionSeq: number)",
        );
      }
      if (!Number.isInteger(args[1]) || args[1] < 0) {
        throw new Error("set-overview-native-hidden transitionSeq must be a non-negative integer");
      }
      return { op, hidden: args[0], transitionSeq: args[1] };
    }
    default:
      throw new Error(`Unknown IPC operation: ${op}`);
  }
}
