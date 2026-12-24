import {
  computeStripLayout,
  targetRevealScrollX,
  visibleFrames,
  type StripLayout,
} from "./layout.shared.js";
import type { StripSnapshot } from "../../platform/ipc.js";
import { slide } from "./slide.main.js";
import { View, WebContentsView, type BrowserWindow } from "electron";
import { localPreloadPath, overlayUiPath, stripUiPath } from "../../platform/paths.js";
import {
  DESKTOP_IPC_CHANNEL,
  WEB_CONTENT_PREFERENCES,
  type DesktopWorkspaceSnapshot,
  type OverlayStateUI,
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

function sheetLayer() {
  const group = new View();
  const strip = localView();
  group.addChildView(strip);
  group.setVisible(false);
  return { group, strip, id: "", index: 0, x: 0, y: 0, frames: new Map<string, SurfaceBounds>() };
}

type Layer = ReturnType<typeof sheetLayer>;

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
    widthMode: false,
    toastWidth: 0,
    toastHeight: 0,
  };
  get widthMode() {
    return this.overlayState.widthMode;
  }
  private width = 0;
  private height = 0;
  private layout?: StripLayout;
  private currentStrip?: StripSnapshot;
  private readonly positions = new Map<string, { x: number; focusId: string | null }>();
  private focusId: string | null = null;
  private overview = false;
  private startupReveal = true;
  private maxX = 0;
  private gap = 0;
  private bounds?: SurfaceBounds;

  private pan(x: number) {
    if (!this.layout || !this.bounds) return;
    const layer = this.active;
    layer.x = Math.max(0, Math.min(Math.max(this.maxX, layer.x), Math.round(x)));
    this.place(layer);
    const frames = visibleFrames(this.layout, layer.x, this.gap, this.bounds);
    if (frames.size === layer.frames.size && [...frames.keys()].every((id) => layer.frames.has(id)))
      return;
    layer.frames = frames;
    this.syncVisible();
  }

  scroll(delta: number) {
    this.startupReveal = false;
    this.cancelPan?.();
    this.pan(this.active.x + delta);
  }

  previewResize(komaId: string, width: number | null) {
    if (!this.currentStrip || !this.bounds) return;
    const sheet = this.currentStrip.sheets[this.currentStrip.activeSheetIndex];
    if (!sheet) return;
    const preview = width === null ? null : { komaId, width };
    const layout = computeStripLayout(sheet.komas, this.bounds.width, this.gap, preview);
    const stripWidth = Math.max(this.bounds.width, Math.ceil(layout.totalWidth));
    const layer = this.active;
    const prevStripBounds = layer.strip.getBounds();
    const prevX = layer.x;
    this.layout = layout;
    this.maxX = stripWidth - this.bounds.width;
    layer.x = Math.min(layer.x, this.maxX);
    layer.frames = visibleFrames(layout, layer.x, this.gap, this.bounds);
    const grew = stripWidth > prevStripBounds.width;
    if (grew) {
      layer.strip.setBounds({ x: 0, y: 0, width: stripWidth, height: this.bounds.height });
    }
    if (grew || layer.x !== prevX) {
      this.place(layer);
    }
    this.syncVisible();
  }

  centerFocused() {
    if (!this.focusId || !this.layout) return;
    const target = targetRevealScrollX(
      this.layout,
      this.focusId,
      this.active.x,
      this.gap,
      "always",
    );
    if (target !== null) this.animateTo(target);
  }

  private animateTo(target: number) {
    this.cancelPan?.();
    this.cancelPan = slide(this.active.x, target, (x) => this.pan(x));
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
    layer.group.setBounds({ x: -layer.x, y: layer.y, width, height });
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
        previous.frames.clear();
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
      this.positions.set(previous.id, { x: previous.x, focusId: this.focusId });
      const live = new Set(snapshot.sheets.map((s) => s.id));
      for (const id of this.positions.keys()) if (!live.has(id)) this.positions.delete(id);
    }
    const saved = switched ? this.positions.get(sheet.id) : undefined;
    const overview = snapshot.mode === "overview";
    const isInitial = !this.layout;
    const resized = this.layout !== undefined && this.layout.viewportWidth !== bounds.width;
    const nextFocusId = sheet.focusedKomaId ?? null;
    if (!isInitial && (switched || overview || nextFocusId !== this.focusId)) {
      this.startupReveal = false;
    }
    const gap = snapshot.config.defaultGap;
    const layout = computeStripLayout(sheet.komas, bounds.width, gap);
    const width = Math.max(bounds.width, Math.ceil(layout.totalWidth));
    const startupSnap = this.startupReveal && resized && !overview;
    const prevSlot =
      this.focusId && this.layout
        ? this.layout.slots.find((s) => s.id === this.focusId)
        : undefined;
    const nextSlot = nextFocusId ? layout.slots.find((s) => s.id === nextFocusId) : undefined;
    const focusedMoved =
      prevSlot !== undefined &&
      nextSlot !== undefined &&
      (prevSlot.x !== nextSlot.x || prevSlot.width !== nextSlot.width);
    // Keep the focused card at its screen coordinate during background inserts.
    const backgroundInsert =
      !switched &&
      !resized &&
      !overview &&
      !this.overview &&
      this.layout &&
      layout.slots.length > this.layout.slots.length &&
      prevSlot &&
      nextSlot &&
      prevSlot.id === nextSlot.id;
    if (backgroundInsert && nextSlot.x !== prevSlot.x) {
      this.cancelPan?.();
      previous.x = Math.max(0, previous.x + nextSlot.x - prevSlot.x);
    }
    const reveal =
      !backgroundInsert &&
      (revealFocused || startupSnap) &&
      (switched ||
        sheet.focusedKomaId !== this.focusId ||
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
        nextFocusId === this.focusId &&
        overview === this.overview &&
        layout.totalWidth === this.layout?.totalWidth);
    this.layout = layout;
    this.bounds = bounds;
    this.gap = gap;
    this.focusId = sheet.focusedKomaId ?? null;
    this.maxX = width - bounds.width;
    if (switched) this.active = previous === this.layers[0] ? this.layers[1] : this.layers[0];
    const layer = this.active;
    if (switched) layer.x = saved?.x ?? 0;
    layer.id = sheet.id;
    layer.index = snapshot.activeSheetIndex;
    if (!keepPosition) layer.x = Math.min(layer.x, this.maxX);
    const target =
      reveal && !overview && this.focusId && saved?.focusId !== this.focusId
        ? targetRevealScrollX(layout, this.focusId, layer.x, gap, snapshot.config.centerFocused)
        : null;
    if (reveal) this.cancelPan?.();
    if (switched || this.overview || startupSnap) layer.x = Math.round(target ?? layer.x);
    layer.frames = visibleFrames(layout, layer.x, gap, bounds);
    if (switched) for (const id of layer.frames.keys()) previous.frames.delete(id);
    layer.strip.setBounds({ x: 0, y: 0, width, height: bounds.height });
    this.currentStrip = { ...snapshot, webHeaders };
    if (switched && previous.id && !overview && !this.overview) {
      this.slide(previous, layer.index >= previous.index ? 1 : -1);
    } else {
      if (switched) {
        this.cancelSlide?.();
        previous.group.setVisible(false);
        previous.frames.clear();
        this.outgoing = undefined;
        layer.y = 0;
      }
      this.place(layer);
    }
    layer.group.setVisible(true);
    this.sendStrip();
    if (overview || this.overview)
      this.overlay.webContents.send(DESKTOP_IPC_CHANNEL + ":overview-scroll", layer.x);
    this.overview = overview;
    if (target !== null && Math.round(target) !== layer.x) this.animateTo(target);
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
      this.widthMode ? "width-mode" : this.currentStrip.mode,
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
      this.win.contentView.removeChildView(this.overlay);
      if (raised) this.win.contentView.addChildView(this.overlay);
      else this.win.contentView.addChildView(this.overlay, 0);
    }
  }

  frames() {
    return this.outgoing
      ? new Map([...this.outgoing.frames, ...this.active.frames])
      : this.active.frames;
  }

  get previousId() {
    return this.outgoing?.id;
  }
}
