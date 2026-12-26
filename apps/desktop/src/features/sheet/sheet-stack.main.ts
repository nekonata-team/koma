import {
  computeStripLayout,
  targetRevealScrollX,
  computeVisibleContentBounds,
  type StripLayout,
} from "./layout.shared.js";
import type { StripSnapshot } from "../../platform/ipc.js";
import { slide } from "./slide.main.js";
import { View, WebContentsView, type BrowserWindow } from "electron";
import { localPreloadPath, overlayUiPath, stripUiPath } from "../../platform/paths.js";
import {
  DESKTOP_IPC_CHANNEL,
  KomaId,
  WEB_CONTENT_PREFERENCES,
  type DesktopWorkspaceSnapshot,
  type OverlayStateUI,
  type SheetId,
  type SurfaceBounds,
} from "../../shared/contract.js";

function localView() {
  const view = new WebContentsView({
    webPreferences: {
      ...WEB_CONTENT_PREFERENCES,
      backgroundThrottling: false,
      preload: localPreloadPath(),
    },
  });
  view.webContents.on("will-navigate", (event) => event.preventDefault());
  view.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  return view;
}

interface Layer {
  group: View;
  strip: WebContentsView;
  id: SheetId | undefined;
  index: number;
  scrollX: number;
  y: number;
  contentBoundsByKomaId: Map<string, SurfaceBounds>;
}

function sheetLayer(): Layer {
  const group = new View();
  const strip = localView();
  group.addChildView(strip);
  group.setVisible(false);
  return {
    group,
    strip,
    id: undefined,
    index: 0,
    scrollX: 0,
    y: 0,
    contentBoundsByKomaId: new Map<string, SurfaceBounds>(),
  };
}

// Keep at most the incoming and outgoing strips, regardless of workspace size.
export class SheetStack {
  readonly overlay = localView();
  readonly layers = [sheetLayer(), sheetLayer()] as const;
  active: Layer = this.layers[0];
  private outgoing: Layer | undefined;
  private cancelPan?: () => void;
  private cancelSlide?: () => void;
  private raised = false;
  modal = false;
  private overlayState: OverlayStateUI = {
    modal: false,
    overview: false,
    toastWidth: 0,
    toastHeight: 0,
  };
  private width = 0;
  private height = 0;
  private layout?: StripLayout;
  private currentStrip?: StripSnapshot;
  private readonly positions = new Map<
    SheetId,
    { scrollX: number; focusedKomaId: KomaId | null }
  >();
  private focusedKomaId: KomaId | null = null;
  private overview = false;
  private startupReveal = true;
  private maxScrollX = 0;
  private gap = 0;
  private bounds?: SurfaceBounds;

  private pan(x: number) {
    if (!this.layout || !this.bounds) return;
    const layer = this.active;
    layer.scrollX = Math.max(0, Math.min(Math.max(this.maxScrollX, layer.scrollX), Math.round(x)));
    this.place(layer);
    const contentBoundsByKomaId = computeVisibleContentBounds(
      this.layout,
      layer.scrollX,
      this.gap,
      this.bounds,
    );
    if (
      contentBoundsByKomaId.size === layer.contentBoundsByKomaId.size &&
      [...contentBoundsByKomaId.keys()].every((id) => layer.contentBoundsByKomaId.has(id))
    )
      return;
    layer.contentBoundsByKomaId = contentBoundsByKomaId;
    this.syncVisible();
  }

  scroll(delta: number) {
    this.startupReveal = false;
    this.cancelPan?.();
    this.pan(this.active.scrollX + delta);
  }

  previewResize(komaId: string, width: number | null) {
    if (!this.currentStrip || !this.bounds) return;
    const sheet = this.currentStrip.sheets[this.currentStrip.activeSheetIndex];
    if (!sheet) return;
    const preview = width === null ? null : { komaId: KomaId(komaId), width };
    const layout = computeStripLayout(sheet.komas, this.bounds.width, this.gap, preview);
    const stripWidth = Math.max(this.bounds.width, Math.ceil(layout.totalWidth));
    const layer = this.active;
    const prevStripBounds = layer.strip.getBounds();
    const prevScrollX = layer.scrollX;
    this.layout = layout;
    this.maxScrollX = stripWidth - this.bounds.width;
    layer.scrollX = Math.min(layer.scrollX, this.maxScrollX);
    layer.contentBoundsByKomaId = computeVisibleContentBounds(
      layout,
      layer.scrollX,
      this.gap,
      this.bounds,
    );
    const grew = stripWidth > prevStripBounds.width;
    if (grew) {
      layer.strip.setBounds({ x: 0, y: 0, width: stripWidth, height: this.bounds.height });
    }
    if (grew || layer.scrollX !== prevScrollX) {
      this.place(layer);
    }
    this.syncVisible();
  }

  centerFocused() {
    if (!this.focusedKomaId || !this.layout) return;
    const target = targetRevealScrollX(
      this.layout,
      this.focusedKomaId,
      this.active.scrollX,
      this.gap,
      "always",
    );
    if (target !== null) this.animateTo(target);
  }

  private animateTo(target: number) {
    this.cancelPan?.();
    this.cancelPan = slide(this.active.scrollX, target, (x) => this.pan(x));
  }

  constructor(
    private win: BrowserWindow,
    private syncVisible: () => void,
  ) {
    this.overlay.setBackgroundColor("#00000000");
    win.contentView.addChildView(this.overlay);
    for (const { group } of this.layers) win.contentView.addChildView(group);
    this.resize();
    win.on("closed", () => {
      this.cancelPan?.();
      this.cancelSlide?.();
      for (const view of [this.overlay, ...this.layers.map((l) => l.strip)]) {
        if (!view.webContents.isDestroyed()) view.webContents.close();
      }
    });
  }

  async load() {
    await Promise.all(this.layers.map((l) => l.strip.webContents.loadFile(stripUiPath())));
    await this.overlay.webContents.loadFile(overlayUiPath());
  }

  resize() {
    const bounds = this.win.getContentBounds();
    this.width = bounds.width;
    this.height = bounds.height;
    this.setOverlay(this.overlayState);
  }

  private place(layer: Layer) {
    const { width, height } = layer.strip.getBounds();
    layer.group.setBounds({ x: -layer.scrollX, y: layer.y, width, height });
  }

  private slide(previous: Layer, direction: number) {
    this.cancelSlide?.();
    const next = this.active;
    const from =
      previous.y === 0 || Math.sign(previous.y) === -direction
        ? previous.y + direction * this.height
        : direction * this.height;
    this.outgoing = previous;
    this.cancelSlide = slide(
      from,
      0,
      (y) => {
        next.y = y;
        previous.y = y - direction * this.height;
        this.place(previous);
        this.place(next);
      },
      () => {
        previous.group.setVisible(false);
        previous.contentBoundsByKomaId.clear();
        this.outgoing = undefined;
        this.syncVisible();
      },
    );
  }

  update(
    snapshot: DesktopWorkspaceSnapshot,
    bounds: SurfaceBounds,
    webHeaders: StripSnapshot["webHeaders"] = {},
    revealFocused = true,
  ) {
    const sheet = snapshot.sheets[snapshot.activeSheetIndex];
    if (!sheet) return;
    const previous = this.active;
    const switched = previous.id !== sheet.id;
    if (switched && previous.id) {
      this.positions.set(previous.id, {
        scrollX: previous.scrollX,
        focusedKomaId: this.focusedKomaId,
      });
      const live = new Set(snapshot.sheets.map((s) => s.id));
      for (const id of this.positions.keys()) if (!live.has(id)) this.positions.delete(id);
    }
    const saved = switched ? this.positions.get(sheet.id) : undefined;
    const overview = snapshot.mode === "overview";
    const isInitial = !this.layout;
    const resized = this.layout !== undefined && this.layout.viewportWidth !== bounds.width;
    const nextFocusedKomaId = sheet.focusedKomaId ?? null;
    if (!isInitial && (switched || overview || nextFocusedKomaId !== this.focusedKomaId)) {
      this.startupReveal = false;
    }
    const gap = snapshot.config.defaultGap;
    const layout = computeStripLayout(sheet.komas, bounds.width, gap);
    const width = Math.max(bounds.width, Math.ceil(layout.totalWidth));
    const startupSnap = this.startupReveal && resized && !overview;
    const prevItem =
      this.focusedKomaId && this.layout
        ? this.layout.items.find((s) => s.id === this.focusedKomaId)
        : undefined;
    const nextItem = nextFocusedKomaId
      ? layout.items.find((s) => s.id === nextFocusedKomaId)
      : undefined;
    const focusedMoved =
      prevItem !== undefined &&
      nextItem !== undefined &&
      (prevItem.x !== nextItem.x || prevItem.width !== nextItem.width);
    // Keep the focused card at its screen coordinate during background inserts.
    const backgroundInsert =
      !switched &&
      !resized &&
      !overview &&
      !this.overview &&
      this.layout &&
      layout.items.length > this.layout.items.length &&
      prevItem &&
      nextItem &&
      prevItem.id === nextItem.id;
    if (backgroundInsert && nextItem.x !== prevItem.x) {
      this.cancelPan?.();
      previous.scrollX = Math.max(0, previous.scrollX + nextItem.x - prevItem.x);
    }
    const reveal =
      !backgroundInsert &&
      (revealFocused || startupSnap) &&
      (switched ||
        sheet.focusedKomaId !== this.focusedKomaId ||
        focusedMoved ||
        this.overview !== overview ||
        width !== this.active.strip.getBounds().width ||
        this.layout?.viewportWidth !== bounds.width);
    // An insert can preserve trailing whitespace beyond the normal scroll limit.
    const keepPosition =
      backgroundInsert ||
      (!switched &&
        !resized &&
        !focusedMoved &&
        nextFocusedKomaId === this.focusedKomaId &&
        overview === this.overview &&
        layout.totalWidth === this.layout?.totalWidth);
    this.layout = layout;
    this.bounds = bounds;
    this.gap = gap;
    this.focusedKomaId = sheet.focusedKomaId ?? null;
    this.maxScrollX = width - bounds.width;
    if (switched) this.active = previous === this.layers[0] ? this.layers[1] : this.layers[0];
    const layer = this.active;
    if (switched) layer.scrollX = saved?.scrollX ?? 0;
    layer.id = sheet.id;
    layer.index = snapshot.activeSheetIndex;
    if (!keepPosition) layer.scrollX = Math.min(layer.scrollX, this.maxScrollX);
    const target =
      reveal && !overview && this.focusedKomaId && saved?.focusedKomaId !== this.focusedKomaId
        ? targetRevealScrollX(
            layout,
            this.focusedKomaId,
            layer.scrollX,
            gap,
            snapshot.config.centerFocused,
          )
        : null;
    if (reveal) this.cancelPan?.();
    if (switched || this.overview || startupSnap)
      layer.scrollX = Math.round(target ?? layer.scrollX);
    layer.contentBoundsByKomaId = computeVisibleContentBounds(layout, layer.scrollX, gap, bounds);
    if (switched)
      for (const id of layer.contentBoundsByKomaId.keys())
        previous.contentBoundsByKomaId.delete(id);
    layer.strip.setBounds({ x: 0, y: 0, width, height: bounds.height });
    this.currentStrip = { ...snapshot, webHeaders };
    if (switched && previous.id && !overview && !this.overview) {
      this.slide(previous, layer.index >= previous.index ? 1 : -1);
    } else {
      if (switched) {
        this.cancelSlide?.();
        previous.group.setVisible(false);
        previous.contentBoundsByKomaId.clear();
        this.outgoing = undefined;
        layer.y = 0;
      }
      this.place(layer);
    }
    layer.group.setVisible(true);
    this.sendStrip();
    if (overview || this.overview)
      this.overlay.webContents.send(DESKTOP_IPC_CHANNEL + ":overview-scroll", layer.scrollX);
    this.overview = overview;
    if (target !== null && Math.round(target) !== layer.scrollX) this.animateTo(target);
  }

  setWebLoading(komaId: string, loading: boolean) {
    const header = this.currentStrip?.webHeaders[komaId];
    if (!header || header.loading === loading) return;
    header.loading = loading;
    this.sendStrip();
  }

  private sendStrip() {
    if (!this.currentStrip || !this.bounds || this.active.strip.webContents.isDestroyed()) return;
    this.active.strip.webContents.send(
      DESKTOP_IPC_CHANNEL + ":strip",
      this.currentStrip,
      this.bounds.width,
      this.currentStrip.mode,
    );
  }

  setOverlay(layout: OverlayStateUI) {
    this.overlayState = layout;
    this.modal = layout.modal || layout.overview;
    // A toast must not intercept clicks outside its own corner.
    const toast = !this.modal && layout.toastWidth > 0;
    const raised = this.modal || toast;
    const x = toast ? Math.max(0, this.width - layout.toastWidth) : 0;
    const y = toast ? Math.max(0, this.height - layout.toastHeight) : 0;
    this.overlay.setBounds({ x, y, width: this.width - x, height: this.height - y });
    if (this.raised !== raised) {
      this.raised = raised;
      // Reordering via addChildView without removeChildView preserves overlay focus.
      const wasFocused = this.overlay.webContents.isFocused();
      if (raised) this.win.contentView.addChildView(this.overlay);
      else this.win.contentView.addChildView(this.overlay, 0);
      if (wasFocused && !this.overlay.webContents.isFocused()) {
        this.overlay.webContents.focus();
      }
    }
  }

  contentBoundsByKomaId() {
    return this.outgoing
      ? new Map([...this.outgoing.contentBoundsByKomaId, ...this.active.contentBoundsByKomaId])
      : this.active.contentBoundsByKomaId;
  }

  get previousId() {
    return this.outgoing?.id;
  }
}
