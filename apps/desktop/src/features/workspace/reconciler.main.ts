import type { BrowserWindow, View, WebContents } from "electron";
import {
  DESKTOP_IPC_CHANNEL,
  type DesktopCommandRequest,
  type DesktopKomaSnapshot,
  type DesktopWorkspaceSnapshot,
  type KomaId,
  type NativeDesktopBridge,
  type SurfaceBounds,
} from "../../shared/contract.js";
import type { StripSnapshot } from "../../platform/ipc.js";
import type { TerminalCellMetrics } from "../sheet/layout.shared.js";
import type { OverviewCaptureCoordinator } from "../overview/capture-coordinator.main.js";
import type { SheetStack } from "../sheet/sheet-stack.main.js";

import type { WebKomaRegistry } from "../web/web-koma-registry.main.js";
import { isLocalHtmlUrl } from "../web/web-bridges.main.js";
import { syncWebViewsAndTerminals, type TerminalSyncTarget } from "./lifecycle.main.js";

export function formatProfileLabel(profileId: string | undefined, isPrivate: boolean): string {
  if (isPrivate || !profileId) return "Private";
  return profileId === "default" ? "Default" : profileId;
}

export function formatWindowTitle(
  profileLabel: string,
  mode: DesktopWorkspaceSnapshot["mode"],
  sheetLabel?: string,
): string {
  const modeLabel =
    mode === "overview"
      ? "OVERVIEW"
      : mode === "width-mode"
        ? "WIDTH MODE"
        : mode === "koma-mode"
          ? "KOMA MODE"
          : "CONTENT INPUT";
  const scope = sheetLabel ? `${profileLabel} / ${sheetLabel}` : profileLabel;
  return `Koma [${scope}] — ${modeLabel}`;
}

type FocusTarget = Pick<WebContents, "focus" | "isFocused">;
interface WorkspaceReconcilerDeps<Group> {
  win: Pick<BrowserWindow, "isDestroyed" | "isVisible" | "isFocused" | "setTitle">;
  profileLabel: string;
  sessionId: string;
  native: Pick<NativeDesktopBridge, "getDesktopWorkspace">;
  stack: Pick<SheetStack, "update" | "contentBoundsByKomaId" | "previousId" | "modal"> & {
    active: {
      id?: string | undefined;
      group: Group;
      contentBoundsByKomaId: SheetStack["active"]["contentBoundsByKomaId"];
      strip: { webContents: FocusTarget };
    };
    overlay: { webContents: FocusTarget & Pick<WebContents, "send"> };
  };
  webRegistry: Pick<WebKomaRegistry, "ensureView" | "getRawView" | "views" | "failedWebUrls"> & {
    bridges: Pick<
      WebKomaRegistry["bridges"],
      "setVimiumOverride" | "enableKomaApi" | "isVimiumEnabled"
    >;
    webManager: Pick<WebKomaRegistry["webManager"], "getState">;
    reparentToActiveLayer(oldGroup: Group, nextGroup: Group, ids: Iterable<string>): void;
  };
  terminals: TerminalSyncTarget;
  overview: Pick<OverviewCaptureCoordinator, "isNativeHidden" | "captureBackground" | "prune">;
  getDefaultBounds: () => SurfaceBounds;
  getTerminalMetrics?: () => TerminalCellMetrics | undefined;
  executeCommand: (req: DesktopCommandRequest) => void;
}

export class WorkspaceReconciler<Group = View> {
  // Only Web Komas present at startup are eligible. Never suspend a live page.
  private deferredWeb?: Map<string, DesktopKomaSnapshot>;
  private focusedWebIdState: KomaId | undefined;
  private focusTarget: FocusTarget | undefined;
  private lastTitle: string | undefined;
  private workspaceChangeQueued = false;
  private queuedRevealFocused = true;

  constructor(private readonly deps: WorkspaceReconcilerDeps<Group>) {}

  get focusedWebId(): KomaId | undefined {
    return this.focusedWebIdState;
  }

  focusWorkspaceKoma(komaId: KomaId): void {
    try {
      const snapshot = this.deps.native.getDesktopWorkspace(this.deps.sessionId);
      const sheet = snapshot.sheets[snapshot.activeSheetIndex];
      if (snapshot.mode === "overview" || !sheet?.komas.some((koma) => koma.id === komaId)) return;
      if (snapshot.mode === "content-input" && sheet.focusedKomaId === komaId) return;
      this.deps.executeCommand({ op: "focus-koma", komaId, reveal: false });
    } catch {
      // The Web Koma may have closed before its focus event was processed.
    }
  }

  private openWeb(koma: DesktopKomaSnapshot, url: string): void {
    const { webRegistry } = this.deps;
    webRegistry.ensureView(koma.id, url);
    if (koma.vimiumOverride !== undefined) {
      webRegistry.bridges.setVimiumOverride(koma.id, koma.vimiumOverride ? "enabled" : "disabled");
    }
    if (koma.komaApiEnabled && isLocalHtmlUrl(koma.detail)) {
      webRegistry.bridges.enableKomaApi(koma.id, koma.detail);
    }
  }

  prepareDeferredWeb(komaId: string): string | undefined {
    const koma = this.deferredWeb?.get(komaId);
    if (!koma) return undefined;
    // IPC owns the first navigation so it can await it or replace it with the requested URL.
    this.openWeb(koma, "about:blank");
    this.deferredWeb?.delete(komaId);
    return koma.detail || "about:blank";
  }

  sync(snapshot?: DesktopWorkspaceSnapshot, render = true, revealFocused = true): void {
    try {
      const { win, profileLabel, sessionId, native, stack, webRegistry, terminals, overview } =
        this.deps;
      const ui = stack.overlay.webContents;
      const snap = snapshot ?? native.getDesktopWorkspace(sessionId);
      const activeSheet = snap.sheets[snap.activeSheetIndex];
      const title = formatWindowTitle(profileLabel, snap.mode, activeSheet?.label);
      if (title !== this.lastTitle && !win.isDestroyed()) {
        this.lastTitle = title;
        win.setTitle(title);
      }
      const bounds = this.deps.getDefaultBounds();

      const validKomaIds = new Set<KomaId>();
      const deferred = new Map<string, DesktopKomaSnapshot>();
      for (const sheet of snap.sheets) {
        for (const koma of sheet.komas) {
          validKomaIds.add(koma.id);
          if (koma.kind !== "web" || webRegistry.getRawView(koma.id)) continue;
          if (
            sheet !== snap.sheets[snap.activeSheetIndex] &&
            (!this.deferredWeb || this.deferredWeb.has(koma.id))
          ) {
            deferred.set(koma.id, koma);
          } else {
            this.openWeb(koma, koma.detail || "about:blank");
          }
        }
      }
      for (const koma of snap.drawer) {
        validKomaIds.add(koma.id);
      }
      this.deferredWeb = deferred;
      overview.prune(validKomaIds);

      if (render) {
        const old = stack.active;
        if (
          snap.mode !== "overview" &&
          old.id !== undefined &&
          activeSheet !== undefined &&
          old.id !== activeSheet.id
        ) {
          overview.captureBackground(
            [...old.contentBoundsByKomaId.keys()].filter((id) => validKomaIds.has(id)),
          );
        }
        const webHeaders: StripSnapshot["webHeaders"] = {};
        for (const koma of snap.sheets[snap.activeSheetIndex]?.komas ?? []) {
          if (koma.kind !== "web") continue;
          const state = webRegistry.webManager.getState(koma.id);
          const failure = state?.lastError;
          webHeaders[koma.id] = {
            loading: state?.loading ?? false,
            ...(failure && {
              failure: {
                url: failure.validatedURL,
                reason: failure.errorDescription || `Network error ${String(failure.errorCode)}`,
                canGoBack: state.canGoBack,
              },
            }),
            vimiumOff: !webRegistry.bridges.isVimiumEnabled(koma.id, koma.detail),
          };
        }
        stack.update(snap, bounds, webHeaders, revealFocused);
        if (old !== stack.active) {
          webRegistry.reparentToActiveLayer(
            old.group,
            stack.active.group,
            stack.active.contentBoundsByKomaId.keys(),
          );
        }
      }

      const windowFocused = !win.isVisible() || win.isFocused();
      // The trusted strip renders the error in place of the failed WebContents.
      let frames = stack.contentBoundsByKomaId();
      if (webRegistry.failedWebUrls.size) {
        frames = new Map(frames);
        for (const id of webRegistry.failedWebUrls.keys()) frames.delete(id);
      }
      syncWebViewsAndTerminals(
        snap,
        webRegistry.views,
        terminals,
        bounds,
        frames,
        stack.previousId,
        windowFocused,
        this.deps.getTerminalMetrics?.(),
      );

      const selected = snap.sheets[snap.activeSheetIndex]?.focusedKomaId;
      const next =
        snap.mode === "content-input" &&
        !overview.isNativeHidden() &&
        selected &&
        webRegistry.views.getSnapshot(selected)?.visibility === "visible"
          ? selected
          : undefined;
      this.focusedWebIdState = stack.modal ? undefined : next;

      const target =
        stack.modal || snap.mode !== "content-input" || !selected
          ? ui
          : ((next ? webRegistry.getRawView(next)?.webContents : stack.active.strip.webContents) ??
            ui);
      if (target !== this.focusTarget || (!target.isFocused() && win.isFocused())) {
        this.focusTarget = target;
        target.focus();
      }
    } catch {
      // Ignore if session is shutting down.
    }
  }

  scheduleChange(revealFocused = true): void {
    if (!this.workspaceChangeQueued) {
      this.workspaceChangeQueued = true;
      this.queuedRevealFocused = revealFocused;
      queueMicrotask(() => {
        const reveal = this.queuedRevealFocused;
        this.workspaceChangeQueued = false;
        this.queuedRevealFocused = true;
        this.publishChange(reveal);
      });
    } else if (revealFocused) {
      this.queuedRevealFocused = true;
    }
  }

  publishChange(revealFocused = true): void {
    if (this.deps.win.isDestroyed()) return;
    this.sync(undefined, true, revealFocused);
    this.deps.stack.overlay.webContents.send(`${DESKTOP_IPC_CHANNEL}:workspace-changed`);
  }
}
