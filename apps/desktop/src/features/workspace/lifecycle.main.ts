import { isValidKomaId, type KomaId, type SheetId } from "../../shared/ids.js";
import type { TerminalCellMetrics } from "../../platform/ipc.js";
import { computeWorkspaceContentBounds } from "../sheet/layout.shared.js";
import type {
  DesktopCommandRequest,
  DesktopCommandResult,
  DesktopConfigSnapshot,
  DesktopTerminalLaunch,
  DesktopTerminalIpcRequest,
  DesktopWebIpcRequest,
  DesktopWorkspaceSnapshot,
  NativeDesktopBridge,
  OverlayState,
  SurfaceBounds,
} from "../../platform/contract.js";

export interface ViewBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type ViewPlacement = "sheet" | "drawer" | "closed";
type ViewVisibility = "visible" | "offscreen" | "hidden";
type ViewLifecycleState = "active" | "stowed" | "closed";

export interface WebViewHandleLike {
  setBounds(bounds: ViewBounds): void;
  setVisible(visible: boolean): void;
  close(): void;
}

export interface ViewContainerLike {
  addChildView(view: WebViewHandleLike): void;
  removeChildView(view: WebViewHandleLike): void;
}

export type ViewFactory = (komaId: KomaId, partition: string, url: string) => WebViewHandleLike;

export interface ViewSnapshot {
  komaId: KomaId;
  partition: string;
  url: string;
  placement: ViewPlacement;
  visibility: ViewVisibility;
  state: ViewLifecycleState;
  attached: boolean;
  disposed: boolean;
}

interface ManagedView {
  komaId: KomaId;
  partition: string;
  url: string;
  view: WebViewHandleLike;
  placement: ViewPlacement;
  visibility: ViewVisibility;
  state: ViewLifecycleState;
  attached: boolean;
  disposed: boolean;
}

export class ViewLifecycleManager {
  private readonly views = new Map<KomaId, ManagedView>();
  private overviewHidden = false;
  private readonly partition: string;
  private readonly container: ViewContainerLike | null;
  private readonly createViewHandle: ViewFactory;
  private readonly onViewClosed: ((komaId: KomaId) => void) | undefined;

  constructor(options: {
    partition: string;
    container?: ViewContainerLike | null;
    createView: ViewFactory;
    onViewClosed?: (komaId: KomaId) => void;
  }) {
    this.partition = options.partition;
    this.container = options.container ?? null;
    this.createViewHandle = options.createView;
    this.onViewClosed = options.onViewClosed;
  }

  createView(komaId: KomaId, url: string, bounds?: ViewBounds): ViewSnapshot {
    if (!isValidKomaId(komaId)) {
      throw new Error("invalid KomaId format");
    }
    if (this.views.has(komaId)) {
      throw new Error(`View already exists for KomaId: ${komaId}`);
    }

    const view = this.createViewHandle(komaId, this.partition, url);
    const entry: ManagedView = {
      komaId,
      partition: this.partition,
      url,
      view,
      placement: "sheet",
      visibility: bounds ? "visible" : "offscreen",
      state: "active",
      attached: false,
      disposed: false,
    };

    try {
      if (bounds) {
        this.attach(entry);
        entry.view.setBounds(bounds);
        entry.view.setVisible(!this.overviewHidden);
      } else {
        entry.view.setVisible(false);
      }
      this.views.set(komaId, entry);
    } catch (err: unknown) {
      // Recover cleanly without leaking half-created views on placement/attach failure.
      try {
        this.releaseView(entry);
      } catch (cleanupErr: unknown) {
        throw new AggregateError([err, cleanupErr], "View creation and rollback failed", {
          cause: cleanupErr,
        });
      }
      throw err;
    }

    return this.toSnapshot(entry);
  }

  setPlacement(
    komaId: KomaId,
    placement: ViewPlacement,
    options?: { visibleInViewport?: boolean; bounds?: ViewBounds },
  ): ViewSnapshot | null {
    if (placement === "closed") {
      this.closeView(komaId);
      return null;
    }

    const entry = this.views.get(komaId);
    if (!entry || entry.disposed) {
      throw new Error(`Cannot place unknown or closed KomaId: ${komaId}`);
    }

    if (placement === "drawer") {
      // Drawer stow preserves the underlying WebView & session without destroying it.
      this.detach(entry);
      entry.view.setVisible(false);
      entry.placement = "drawer";
      entry.visibility = "hidden";
      entry.state = "stowed";
      return this.toSnapshot(entry);
    }

    // Placement is "sheet".
    entry.placement = "sheet";
    entry.state = "active";
    if (options?.visibleInViewport === false) {
      // Offscreen sheet scroll preserves the WebView & session.
      this.detach(entry);
      entry.view.setVisible(false);
      entry.visibility = "offscreen";
    } else {
      this.attach(entry);
      if (options?.bounds) {
        entry.view.setBounds(options.bounds);
      }
      entry.view.setVisible(!this.overviewHidden);
      entry.visibility = "visible";
    }
    return this.toSnapshot(entry);
  }

  setOverviewHidden(hidden: boolean): void {
    this.overviewHidden = hidden;
    for (const entry of this.views.values()) {
      if (entry.disposed || entry.state !== "active" || entry.visibility !== "visible") {
        continue;
      }
      entry.view.setVisible(!hidden);
    }
  }

  closeView(komaId: KomaId): boolean {
    const entry = this.views.get(komaId);
    if (!entry || entry.disposed) {
      return false;
    }
    entry.disposed = true;
    entry.state = "closed";
    entry.placement = "closed";
    entry.visibility = "hidden";
    this.views.delete(komaId);
    this.releaseView(entry);
    return true;
  }

  private releaseView(entry: ManagedView): void {
    try {
      this.detach(entry);
    } finally {
      try {
        this.onViewClosed?.(entry.komaId);
      } finally {
        entry.view.close();
      }
    }
  }

  disposeAll(): number {
    let count = 0;
    for (const komaId of this.views.keys()) {
      if (this.closeView(komaId)) {
        count += 1;
      }
    }
    return count;
  }

  getSnapshot(komaId: KomaId): ViewSnapshot | undefined {
    const entry = this.views.get(komaId);
    return entry ? this.toSnapshot(entry) : undefined;
  }

  listSnapshots(): ViewSnapshot[] {
    return [...this.views.values()].map((entry) => this.toSnapshot(entry));
  }

  private attach(entry: ManagedView): void {
    if (!entry.attached && this.container) {
      this.container.addChildView(entry.view);
      entry.attached = true;
    }
  }

  private detach(entry: ManagedView): void {
    if (entry.attached && this.container) {
      this.container.removeChildView(entry.view);
      entry.attached = false;
    }
  }

  private toSnapshot(entry: ManagedView): ViewSnapshot {
    return {
      komaId: entry.komaId,
      partition: entry.partition,
      url: entry.url,
      placement: entry.placement,
      visibility: entry.visibility,
      state: entry.state,
      attached: entry.attached,
      disposed: entry.disposed,
    };
  }
}

export class DesktopLifecycleCoordinator {
  private readonly sessionId: string;
  private readonly native: NativeDesktopBridge;
  readonly views: ViewLifecycleManager;
  private config: DesktopConfigSnapshot;
  private readonly onFocusWindow: () => void;
  private readonly getHostDark: (() => boolean) | undefined;
  private readonly onConfigReloaded: ((cfg: DesktopConfigSnapshot) => void) | undefined;
  private readonly onStateChanged: ((revealFocused: boolean) => void) | undefined;
  private readonly onToast: ((message: string) => void) | undefined;
  private readonly onTerminalLaunches: ((launches: DesktopTerminalLaunch[]) => void) | undefined;
  private readonly onTerminalRequests: ((reqs: DesktopTerminalIpcRequest[]) => void) | undefined;
  private readonly onWebRequests: ((reqs: DesktopWebIpcRequest[]) => void) | undefined;
  private readonly onShutdown: (() => void) | undefined;
  private shutdownDone = false;

  constructor(options: {
    sessionId: string;
    native: NativeDesktopBridge;
    views: ViewLifecycleManager;
    initialConfig: DesktopConfigSnapshot;
    onFocusWindow: () => void;
    getHostDark?: (() => boolean) | undefined;
    onConfigReloaded?: ((cfg: DesktopConfigSnapshot) => void) | undefined;
    onStateChanged?: ((revealFocused: boolean) => void) | undefined;
    onToast?: ((message: string) => void) | undefined;
    onTerminalLaunches?: ((launches: DesktopTerminalLaunch[]) => void) | undefined;
    onTerminalRequests?: ((reqs: DesktopTerminalIpcRequest[]) => void) | undefined;
    onWebRequests?: ((reqs: DesktopWebIpcRequest[]) => void) | undefined;
    onShutdown?: (() => void) | undefined;
  }) {
    this.sessionId = options.sessionId;
    this.native = options.native;
    this.views = options.views;
    this.config = options.initialConfig;
    this.onFocusWindow = options.onFocusWindow;
    this.getHostDark = options.getHostDark;
    this.onConfigReloaded = options.onConfigReloaded;
    this.onStateChanged = options.onStateChanged;
    this.onToast = options.onToast;
    this.onTerminalLaunches = options.onTerminalLaunches;
    this.onTerminalRequests = options.onTerminalRequests;
    this.onWebRequests = options.onWebRequests;
    this.onShutdown = options.onShutdown;
  }

  getConfig(): DesktopConfigSnapshot {
    return this.config;
  }

  applyConfig(config: DesktopConfigSnapshot): void {
    this.config = config;
    this.onConfigReloaded?.(config);
  }

  pollOnce(): boolean {
    if (this.shutdownDone) {
      return false;
    }
    const batch = this.native.pollDesktopEvents(this.sessionId);
    if (batch.focusWindow) {
      this.onFocusWindow();
    }
    if (batch.configReloaded) {
      this.applyConfig(this.native.getDesktopWorkspace(this.sessionId).config);
    }
    if (batch.terminalLaunches && batch.terminalLaunches.length > 0) {
      this.onTerminalLaunches?.(batch.terminalLaunches);
    }
    if (batch.stateChanged || batch.configReloaded) {
      this.onStateChanged?.(batch.stateChanged);
    }
    if (batch.toast) this.onToast?.(batch.toast);
    if (batch.terminalRequests && batch.terminalRequests.length > 0) {
      this.onTerminalRequests?.(batch.terminalRequests);
    }
    if (batch.webRequests && batch.webRequests.length > 0) {
      this.onWebRequests?.(batch.webRequests);
    }
    return batch.focusWindow;
  }

  reloadConfig(): { ok: true; config: DesktopConfigSnapshot } | { ok: false; error: string } {
    try {
      const updated = this.native.reloadDesktopConfig(this.sessionId, this.getHostDark?.());
      this.applyConfig(updated);
      return { ok: true, config: updated };
    } catch (err) {
      return {
        ok: false,
        error: err instanceof Error ? err.message : String(err),
      };
    }
  }

  /** Releases all managed views and native session resources at most once. */
  shutdown(): boolean {
    if (this.shutdownDone) {
      return false;
    }
    this.shutdownDone = true;
    this.onShutdown?.();
    this.views.disposeAll();
    this.native.shutdownDesktopSession(this.sessionId);
    return true;
  }
}

export async function executeSheetClose(
  command: Extract<DesktopCommandRequest, { op: "close-sheet" }>,
  options: {
    workspace: () => DesktopWorkspaceSnapshot;
    confirmBeforeUnload: (komaIds: readonly KomaId[]) => Promise<boolean>;
    isActive: () => boolean;
    execute: () => DesktopCommandResult;
  },
): Promise<DesktopCommandResult> {
  const { workspace, confirmBeforeUnload, isActive, execute } = options;
  const expected = new Set(command.komaIds);
  const target = (snapshot: DesktopWorkspaceSnapshot) =>
    snapshot.sheets.find(
      (sheet) =>
        sheet.id === command.sheetId &&
        sheet.komas.length === expected.size &&
        sheet.komas.every((koma) => expected.has(koma.id)),
    );

  const snapshot = workspace();
  const sheet = target(snapshot);
  if (!sheet || !isActive()) return { status: "ok", snapshot, terminalLaunches: [] };

  const webIds = sheet.komas.filter((koma) => koma.kind === "web").map((koma) => koma.id);
  if (webIds.length > 0) {
    const allowed = await confirmBeforeUnload(webIds);
    if (!isActive()) return { status: "ok", snapshot, terminalLaunches: [] };
    const latest = workspace();
    if (!allowed || !target(latest)) {
      return { status: "ok", snapshot: latest, terminalLaunches: [] };
    }
  }
  return execute();
}

export interface TerminalSyncTarget {
  listKomaIds(): KomaId[];
  updateOverlay(komaId: KomaId, bounds: SurfaceBounds, overlay: OverlayState): void;
  syncLayoutBounds?(komaId: KomaId, bounds: SurfaceBounds, metrics: TerminalCellMetrics): void;
  closeTerminal(komaId: KomaId): boolean;
}

export function syncWebViewsAndTerminals(
  snapshot: DesktopWorkspaceSnapshot,
  views: ViewLifecycleManager,
  terminals: TerminalSyncTarget | null | undefined,
  defaultBounds: SurfaceBounds,
  komaFrames?: ReadonlyMap<KomaId, SurfaceBounds>,
  outgoingSheetId?: SheetId,
  windowFocused = true,
  terminalMetrics?: TerminalCellMetrics,
): void {
  const activeSheet = snapshot.sheets[snapshot.activeSheetIndex];
  const outgoing = outgoingSheetId
    ? snapshot.sheets.find((s) => s.id === outgoingSheetId)
    : undefined;
  const focusedKomaId = activeSheet?.focusedKomaId ?? null;
  const onSheetKomaIds = new Set<KomaId>();
  for (const sheet of snapshot.sheets) {
    for (const koma of sheet.komas) {
      onSheetKomaIds.add(koma.id);
    }
  }
  const stowedKomaIds = new Set<KomaId>(snapshot.drawer.map((item) => item.id));

  for (const snap of views.listSnapshots()) {
    if (stowedKomaIds.has(snap.komaId)) {
      if (snap.placement !== "drawer") {
        views.setPlacement(snap.komaId, "drawer");
      }
    } else if (onSheetKomaIds.has(snap.komaId)) {
      // Keep the last visible Web view mounted until Overview captures it.
      if (snapshot.mode === "overview" && komaFrames) continue;
      const frame = komaFrames?.get(snap.komaId);
      const visibleInViewport =
        snapshot.mode !== "overview" &&
        (!komaFrames || Boolean(frame)) &&
        Boolean(
          activeSheet?.komas.some((k) => k.id === snap.komaId) ||
          outgoing?.komas.some((k) => k.id === snap.komaId),
        );
      if (
        (visibleInViewport && frame) ||
        snap.placement !== "sheet" ||
        snap.visibility !== (visibleInViewport ? "visible" : "offscreen")
      ) {
        views.setPlacement(snap.komaId, "sheet", {
          visibleInViewport,
          bounds: frame ?? defaultBounds,
        });
      }
    } else {
      views.closeView(snap.komaId);
    }
  }

  if (!terminals) {
    return;
  }
  const allContentBounds = computeWorkspaceContentBounds(snapshot, defaultBounds);
  for (const komaId of terminals.listKomaIds()) {
    if (stowedKomaIds.has(komaId)) {
      terminals.updateOverlay(komaId, defaultBounds, {
        visible: false,
        focused: false,
        zOrder: 0,
      });
    } else if (onSheetKomaIds.has(komaId)) {
      const frame = komaFrames?.get(komaId);
      const layoutBounds = allContentBounds.get(komaId);
      const visible =
        snapshot.mode !== "overview" &&
        (!komaFrames || Boolean(frame)) &&
        Boolean(
          activeSheet?.komas.some((k) => k.id === komaId) ||
          outgoing?.komas.some((k) => k.id === komaId),
        );
      const focused =
        windowFocused && visible && komaId === focusedKomaId && snapshot.mode === "content-input";
      terminals.updateOverlay(komaId, frame ?? layoutBounds ?? defaultBounds, {
        visible,
        focused,
        zOrder: focused ? 1 : 0,
      });
      if (!visible && terminalMetrics && layoutBounds) {
        terminals.syncLayoutBounds?.(komaId, layoutBounds, terminalMetrics);
      }
    } else {
      terminals.closeTerminal(komaId);
    }
  }
}
