import {
  isHostAction,
  isTrustedIpcSender,
  toNativeCommandRequest,
  type DesktopCommandRequest,
  type DesktopCommandResult,
  type IpcSenderEventLike,
  type KomaId,
  type MainWebContentsLike,
  type NativeDesktopBridge,
  type OverlayStateUI,
  type TerminalSurfaceAction,
} from "./contract.js";
import { validateIpcRequest } from "./ipc-validators.js";
import type { OverviewRevisions, OverviewPrepareResult, OverviewVisibilityResult } from "./ipc.js";

export interface DesktopIpcContext {
  mainWebContents: MainWebContentsLike;
  expectedUiUrl: string;
  expectedStripUrl?: string | undefined;
  native: NativeDesktopBridge;
  sessionId?: string | undefined;
  failedWebUrls?: ReadonlyMap<string, string>;
  overview?:
    | {
        prepareOverview(
          ids: readonly KomaId[],
          transitionSeq: number,
          revisions?: OverviewRevisions,
        ): Promise<OverviewPrepareResult>;
        setNativeHidden(hidden: boolean, transitionSeq: number): OverviewVisibilityResult;
      }
    | undefined;
  onTerminalSurface?: (
    komaId: KomaId,
    action: TerminalSurfaceAction,
  ) => "pointer" | void | Promise<void>;
  onOverlay?: (state: OverlayStateUI) => void;
  activeStrip?: () => MainWebContentsLike;
  allStrips?: () => readonly MainWebContentsLike[];
  executeStripCommand?: (req: DesktopCommandRequest) => DesktopCommandResult;
  executeCommand?:
    | ((req: DesktopCommandRequest) => DesktopCommandResult | Promise<DesktopCommandResult>)
    | undefined;
}

export function createDesktopIpcHandler(ctx: DesktopIpcContext) {
  return (event: IpcSenderEventLike, op: unknown, ...args: unknown[]): unknown => {
    const strip = ctx.activeStrip?.();
    const stripUrl = ctx.expectedStripUrl ?? ctx.expectedUiUrl.replace(/\/[^/]+$/, "/strip.html");
    if (strip && isTrustedIpcSender(event, strip, stripUrl)) {
      const req = validateIpcRequest(op, args);
      if (req.op === "terminal-surface") return ctx.onTerminalSurface?.(req.komaId, req.action);
      if (req.op === "execute-command") return ctx.executeStripCommand?.(req.req);
      throw new Error("Rejected IPC call from Sheet");
    }
    const strips = ctx.allStrips?.() ?? [];
    if (strips.some((candidate) => isTrustedIpcSender(event, candidate, stripUrl))) {
      const req = validateIpcRequest(op, args);
      // An outgoing Sheet layer can still report a trailing resize during a slide.
      if (req.op === "terminal-surface") {
        if (req.action.kind === "resize") return ctx.onTerminalSurface?.(req.komaId, req.action);
        return undefined;
      }
      throw new Error("Rejected IPC call from inactive Sheet");
    }
    if (!isTrustedIpcSender(event, ctx.mainWebContents, ctx.expectedUiUrl)) {
      throw new Error("Rejected IPC call from untrusted sender");
    }
    const req = validateIpcRequest(op, args);
    switch (req.op) {
      case "get-info":
        return ctx.native.desktopInfo();
      case "ping":
        return ctx.native.ping(req.message);
      case "validate-profile-id":
        return ctx.native.validateProfileId(req.raw);
      case "validate-koma-id":
        return ctx.native.validateKomaId(req.raw);
      case "get-workspace": {
        if (!ctx.sessionId) {
          throw new Error("No active desktop session");
        }
        const snapshot = ctx.native.getDesktopWorkspace(ctx.sessionId);
        return ctx.failedWebUrls
          ? { ...snapshot, failedWebUrls: Object.fromEntries(ctx.failedWebUrls) }
          : snapshot;
      }
      case "open-private-workspace":
      case "new-profile":
      case "switch-profile":
        if (!ctx.sessionId) throw new Error("No active desktop session");
        return ctx.native
          .openDesktopWorkspace(ctx.sessionId, req.op, "raw" in req ? req.raw : undefined)
          .catch((error: Error) => error.message);
      case "profile-candidates":
      case "palette-candidates": {
        if (!ctx.sessionId) {
          throw new Error("No active desktop session");
        }
        return ctx.native.getDesktopPaletteCandidates(
          ctx.sessionId,
          req.query,
          req.op === "profile-candidates",
        );
      }
      case "execute-command": {
        if (!ctx.sessionId) {
          throw new Error("No active desktop session");
        }
        if (ctx.executeCommand) {
          return ctx.executeCommand(req.req);
        }
        if (isHostAction(req.req)) {
          throw new Error(`Host action requires Main command handler: ${req.req.op}`);
        }
        return ctx.native.executeDesktopCommand(ctx.sessionId, toNativeCommandRequest(req.req));
      }
      case "set-overlay":
        return ctx.onOverlay?.(req.state);
      case "terminal-surface":
        throw new Error("Terminal input requires the active Sheet");
      case "prepare-overview": {
        if (!ctx.overview) {
          return {
            transitionSeq: req.transitionSeq,
            snapshots: {},
            invalidatedIds: [],
          };
        }
        return ctx.overview.prepareOverview(
          req.visibleKomaIds,
          req.transitionSeq,
          req.knownRevisions,
        );
      }
      case "set-overview-native-hidden": {
        if (!ctx.overview) {
          return { hidden: false, stale: false };
        }
        return ctx.overview.setNativeHidden(req.hidden, req.transitionSeq);
      }
    }
    const unhandled: never = req;
    throw new Error("Unhandled desktop IPC request", { cause: unhandled });
  };
}
