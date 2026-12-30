import {
  KomaId,
  SheetId,
  type DesktopCommandRequest,
  type DesktopSheetSnapshot,
  type DesktopWorkspaceSnapshot,
  type OverviewPrepareResult,
  type OverviewRevisions,
  type OverviewVisibilityResult,
} from "../../shared/contract.js";
import {
  DRAG_THRESHOLD_PX,
  computeDropIndex,
  computeGapX,
  computeStripLayout,
  type StripLayout,
} from "../sheet/layout.shared.js";

type CommandDispatcher = (req: DesktopCommandRequest) => Promise<void>;

export const DEFAULT_OVERVIEW_SCALE = 0.44;
const MIN_OVERVIEW_SCALE = 0.25;
const MAX_OVERVIEW_SCALE = 0.85;
const OVERVIEW_SCALE_STEP = 0.08;
const OVERVIEW_SHEET_GAP = 72;
const OVERVIEW_RENDER_EPS = 0.002;
const OVERVIEW_SNAP_T_EPS = 0.004;

export interface OverviewCameraState {
  t: number;
  camScale: number;
  camX: number;
  camY: number;
}

export interface OverviewWorldTransform {
  scale: number;
  tx: number;
  ty: number;
}

export interface OverviewDropTarget {
  sheetIndex: number;
  sheetId: SheetId;
  insertIndex: number;
}

interface OverviewBridge {
  prepareOverview(
    visibleKomaIds: KomaId[],
    transitionSeq: number,
    knownRevisions?: OverviewRevisions,
  ): Promise<OverviewPrepareResult>;
  setOverviewNativeHidden(
    hidden: boolean,
    transitionSeq: number,
  ): Promise<OverviewVisibilityResult>;
}

export interface OverviewControllerOptions {
  container: HTMLElement;
  viewport: HTMLElement;
  scrollLeft: () => number;
  dispatch: CommandDispatcher;
  bridge: OverviewBridge;
  onSyncVisuals?: (t: number, rendered: boolean) => void;
}

export interface OverviewController {
  sync(snapshot: DesktopWorkspaceSnapshot): void;
  isRendered(): boolean;
  isInOverview(): boolean;
  adjustZoom(deltaSteps: number): void;
  resetZoom(): void;
  destroy(): void;
}

function clampOverviewScale(scale: number): number {
  if (!Number.isFinite(scale)) {
    return DEFAULT_OVERVIEW_SCALE;
  }
  return Math.min(Math.max(scale, MIN_OVERVIEW_SCALE), MAX_OVERVIEW_SCALE);
}

function sheetRowStep(viewportHeight: number): number {
  return Math.max(1, viewportHeight) + OVERVIEW_SHEET_GAP;
}

export function computeOverviewSheetYTop(sheetIndex: number, viewportHeight: number): number {
  return sheetIndex * sheetRowStep(viewportHeight);
}

function computeOverviewBaseCamera(
  sheets: readonly DesktopSheetSnapshot[],
  activeSheetIndex: number,
  viewportWidth: number,
  viewportHeight: number,
  gap: number,
  scale: number,
): { x: number; y: number } {
  const safeScale = clampOverviewScale(scale);
  const visW = viewportWidth / safeScale;
  const visH = viewportHeight / safeScale;

  const activeSheet = sheets[activeSheetIndex];
  let baseX = viewportWidth * 0.5;
  if (activeSheet) {
    const layout = computeStripLayout(activeSheet.komas, viewportWidth, gap);
    const rowW = layout.totalWidth;
    if (rowW <= visW - 80) {
      baseX = rowW * 0.5;
    } else if (activeSheet.focusedKomaId) {
      const item = layout.items.find((s) => s.id === activeSheet.focusedKomaId);
      baseX = item ? (item.x + item.endX) * 0.5 : rowW * 0.5;
    } else {
      baseX = rowW * 0.5;
    }
  }

  const totalH = Math.max(sheets.length, 1) * sheetRowStep(viewportHeight) - OVERVIEW_SHEET_GAP;
  const baseY =
    totalH <= visH - 80
      ? totalH * 0.5
      : computeOverviewSheetYTop(activeSheetIndex, viewportHeight) + viewportHeight * 0.5;

  return { x: baseX, y: baseY };
}

function computeOverviewContentBounds(
  sheets: readonly DesktopSheetSnapshot[],
  viewportWidth: number,
  viewportHeight: number,
  gap: number,
): { minX: number; minY: number; maxX: number; maxY: number } {
  let maxW = viewportWidth;
  for (const sheet of sheets) {
    const layout = computeStripLayout(sheet.komas, viewportWidth, gap);
    if (layout.totalWidth > maxW) {
      maxW = layout.totalWidth;
    }
  }
  const totalH = Math.max(sheets.length, 1) * sheetRowStep(viewportHeight) - OVERVIEW_SHEET_GAP;
  return {
    minX: 0,
    minY: 0,
    maxX: maxW,
    maxY: Math.max(totalH, viewportHeight),
  };
}

function clampOverviewPanOffset(
  panOffset: { x: number; y: number },
  sheets: readonly DesktopSheetSnapshot[],
  activeSheetIndex: number,
  viewportWidth: number,
  viewportHeight: number,
  gap: number,
  scale: number,
): { x: number; y: number } {
  const base = computeOverviewBaseCamera(
    sheets,
    activeSheetIndex,
    viewportWidth,
    viewportHeight,
    gap,
    scale,
  );
  const bounds = computeOverviewContentBounds(sheets, viewportWidth, viewportHeight, gap);
  const camX = Math.min(Math.max(base.x + panOffset.x, bounds.minX), bounds.maxX);
  const camY = Math.min(Math.max(base.y + panOffset.y, bounds.minY), bounds.maxY);
  return { x: camX - base.x, y: camY - base.y };
}

export function didOverviewFocusMove(
  prev: Pick<DesktopWorkspaceSnapshot, "sheets" | "activeSheetIndex"> | null,
  next: Pick<DesktopWorkspaceSnapshot, "sheets" | "activeSheetIndex">,
): boolean {
  if (!prev) return false;
  const prevSheet = prev.sheets[prev.activeSheetIndex];
  const nextSheet = next.sheets[next.activeSheetIndex];
  return (
    prev.activeSheetIndex !== next.activeSheetIndex ||
    prevSheet?.id !== nextSheet?.id ||
    prevSheet?.focusedKomaId !== nextSheet?.focusedKomaId
  );
}

export function computeOverviewCameraTarget(params: {
  inOverview: boolean;
  sheets: readonly DesktopSheetSnapshot[];
  activeSheetIndex: number;
  viewportWidth: number;
  viewportHeight: number;
  scrollLeft: number;
  gap: number;
  scale: number;
  panOffset: { x: number; y: number };
}): OverviewCameraState {
  if (!params.inOverview) {
    return {
      t: 0,
      camScale: 1.0,
      camX: params.scrollLeft + params.viewportWidth * 0.5,
      camY:
        computeOverviewSheetYTop(params.activeSheetIndex, params.viewportHeight) +
        params.viewportHeight * 0.5,
    };
  }
  const s = clampOverviewScale(params.scale);
  const base = computeOverviewBaseCamera(
    params.sheets,
    params.activeSheetIndex,
    params.viewportWidth,
    params.viewportHeight,
    params.gap,
    s,
  );
  return {
    t: 1,
    camScale: s,
    camX: base.x + params.panOffset.x,
    camY: base.y + params.panOffset.y,
  };
}

export function stepOverviewCamera(
  current: OverviewCameraState,
  target: OverviewCameraState,
  dtSeconds: number,
): { state: OverviewCameraState; settled: boolean } {
  const dt = Math.min(Math.max(dtSeconds, 1 / 240), 1 / 15);
  const k = 1 - Math.exp(-16 * dt);

  const next: OverviewCameraState = {
    t: current.t + (target.t - current.t) * k,
    camScale: current.camScale + (target.camScale - current.camScale) * k,
    camX: current.camX + (target.camX - current.camX) * k,
    camY: current.camY + (target.camY - current.camY) * k,
  };

  const settled =
    Math.abs(next.t - target.t) < OVERVIEW_SNAP_T_EPS &&
    Math.abs(next.camScale - target.camScale) < OVERVIEW_SNAP_T_EPS &&
    Math.abs(next.camX - target.camX) < 1.5 &&
    Math.abs(next.camY - target.camY) < 1.5;

  if (settled) {
    return { state: { ...target }, settled: true };
  }
  return { state: next, settled: false };
}

export function computeWorldTransform(
  camera: OverviewCameraState,
  viewportWidth: number,
  viewportHeight: number,
): OverviewWorldTransform {
  const scale = Math.max(camera.camScale, 0.05);
  return {
    scale,
    tx: viewportWidth * 0.5 - camera.camX * scale || 0,
    ty: viewportHeight * 0.5 - camera.camY * scale || 0,
  };
}

export function screenToWorld(
  screenX: number,
  screenY: number,
  transform: OverviewWorldTransform,
): { x: number; y: number } {
  const inv = 1 / Math.max(transform.scale, 0.05);
  return {
    x: (screenX - transform.tx) * inv,
    y: (screenY - transform.ty) * inv,
  };
}

export function computeOverviewDropTarget(
  worldX: number,
  worldY: number,
  sheets: readonly DesktopSheetSnapshot[],
  viewportWidth: number,
  viewportHeight: number,
  gap: number,
): OverviewDropTarget | null {
  const step = sheetRowStep(viewportHeight);
  const rawIndex = Math.floor((worldY + OVERVIEW_SHEET_GAP * 0.5) / step);
  const sheetIndex = Math.min(Math.max(rawIndex, 0), sheets.length - 1);
  const sheet = sheets[sheetIndex];
  if (!sheet) return null;
  const layout = computeStripLayout(sheet.komas, viewportWidth, gap);

  const insertIndex = computeDropIndex(layout.items, worldX);
  return { sheetIndex, sheetId: sheet.id, insertIndex };
}

export function collectVisibleKomaIds(
  sheet: DesktopSheetSnapshot | undefined,
  viewportWidth: number,
  scrollLeft: number,
  gap: number,
): KomaId[] {
  if (!sheet || viewportWidth <= 1) {
    return [];
  }
  const layout = computeStripLayout(sheet.komas, viewportWidth, gap);
  const viewLeft = scrollLeft;
  const viewRight = scrollLeft + viewportWidth;
  return layout.items
    .filter((item) => item.endX > viewLeft && item.x < viewRight)
    .map((item) => item.id);
}

export function zoomOverviewAtPoint(params: {
  nextScale: number;
  pointerX: number;
  pointerY: number;
  lastTransform: OverviewWorldTransform;
  sheets: readonly DesktopSheetSnapshot[];
  activeSheetIndex: number;
  viewportWidth: number;
  viewportHeight: number;
  gap: number;
}): { scale: number; panOffset: { x: number; y: number } } {
  const clampedScale = clampOverviewScale(params.nextScale);
  const worldBefore = screenToWorld(params.pointerX, params.pointerY, params.lastTransform);
  const base = computeOverviewBaseCamera(
    params.sheets,
    params.activeSheetIndex,
    params.viewportWidth,
    params.viewportHeight,
    params.gap,
    clampedScale,
  );
  const camX = worldBefore.x - (params.pointerX - params.viewportWidth * 0.5) / clampedScale;
  const camY = worldBefore.y - (params.pointerY - params.viewportHeight * 0.5) / clampedScale;
  const panOffset = clampOverviewPanOffset(
    { x: camX - base.x, y: camY - base.y },
    params.sheets,
    params.activeSheetIndex,
    params.viewportWidth,
    params.viewportHeight,
    params.gap,
    clampedScale,
  );
  return { scale: clampedScale, panOffset };
}

function faviconLabelForDetail(kind: string, detail: string, label: string): string {
  if (kind === "terminal") {
    return ">_";
  }
  try {
    const parsed = new URL(detail);
    if (parsed.hostname) {
      return parsed.hostname.slice(0, 2).toUpperCase();
    }
  } catch {
    // Fallback to label initial when detail is not a full URL.
  }
  const source = (label || detail || "W").trim();
  return source.slice(0, 2).toUpperCase();
}

function onContextMenu(e: MouseEvent) {
  e.preventDefault();
}

export function createOverviewController(options: OverviewControllerOptions): OverviewController {
  const { container, viewport, dispatch, bridge, onSyncVisuals } = options;

  const world = document.createElement("div");
  world.className = "overview-world";
  const dropIndicator = document.createElement("div");
  dropIndicator.className = "overview-drop-indicator";
  dropIndicator.hidden = true;
  container.replaceChildren(world);

  let latestSnapshot: DesktopWorkspaceSnapshot | null = null;
  let inOverview = false;
  let leavingOverview = false;
  let targetScale = DEFAULT_OVERVIEW_SCALE;
  let panOffset = { x: 0, y: 0 };
  let camera: OverviewCameraState = { t: 0, camScale: 1.0, camX: 600, camY: 380 };
  let lastTransform: OverviewWorldTransform = { scale: 1.0, tx: 0, ty: 0 };
  let transitionSeq = 0;
  let animFrameId: number | null = null;
  let lastFrameMs = 0;

  const cachedSnapshots = new Map<KomaId, { dataUrl: string; revision: number }>();
  const rowLayouts = new Map<SheetId, StripLayout>();

  let drag: {
    pointerId: number;
    button: number;
    komaId: KomaId | undefined;
    sheetId: SheetId | undefined;
    startX: number;
    startY: number;
    startPan: { x: number; y: number };
    moved: boolean;
    dropTarget: OverviewDropTarget | null;
  } | null = null;
  let renderPending = false;

  const currentViewportSize = () => ({
    width: viewport.clientWidth > 1 ? viewport.clientWidth : 1200,
    height: viewport.clientHeight > 1 ? viewport.clientHeight : 760,
  });

  const isRendered = () => inOverview || leavingOverview || camera.t > OVERVIEW_RENDER_EPS;

  const stopAnimation = () => {
    if (animFrameId !== null) {
      window.cancelAnimationFrame(animFrameId);
      animFrameId = null;
    }
    lastFrameMs = 0;
  };

  const applyTransform = () => {
    const vp = currentViewportSize();
    lastTransform = computeWorldTransform(camera, vp.width, vp.height);
    world.style.transform = `translate3d(${String(lastTransform.tx)}px, ${String(lastTransform.ty)}px, 0) scale(${String(lastTransform.scale)})`;
    container.style.setProperty("--overview-t", String(camera.t));
    const rendered = isRendered();
    container.hidden = !rendered;
    container.classList.toggle("is-active", rendered);
    onSyncVisuals?.(camera.t, rendered);
  };

  const renderWorld = () => {
    if (drag) {
      renderPending = true;
      return;
    }
    renderPending = false;
    if (!latestSnapshot) {
      return;
    }
    const vp = currentViewportSize();
    const gap = latestSnapshot.config.defaultGap;
    const radius = latestSnapshot.config.defaultRadius;
    const sheets = latestSnapshot.sheets;
    const activeIdx = latestSnapshot.activeSheetIndex;

    world.replaceChildren();
    rowLayouts.clear();

    for (const [sheetIdx, sheet] of sheets.entries()) {
      const layout = computeStripLayout(sheet.komas, vp.width, gap);
      rowLayouts.set(sheet.id, layout);

      const row = document.createElement("section");
      row.className =
        sheetIdx === activeIdx ? "overview-sheet-row is-active" : "overview-sheet-row";
      row.dataset.sheetId = sheet.id;
      row.style.top = `${String(computeOverviewSheetYTop(sheetIdx, vp.height))}px`;
      row.style.width = `${String(Math.max(layout.totalWidth, vp.width))}px`;
      row.style.height = `${String(vp.height)}px`;

      const rowLabel = document.createElement("div");
      rowLabel.className = "overview-sheet-label";
      rowLabel.textContent = sheet.label;
      row.appendChild(rowLabel);

      for (const item of layout.items) {
        const isFocused = sheetIdx === activeIdx && sheet.focusedKomaId === item.id;
        const card = document.createElement("article");
        card.className = isFocused ? "overview-koma-card is-focused" : "overview-koma-card";
        card.dataset.komaId = item.id;
        card.style.left = `${String(item.x)}px`;
        card.style.top = `${String(gap)}px`;
        card.style.width = `${String(item.width)}px`;
        card.style.height = `${String(Math.max(vp.height - 2 * gap, 40))}px`;
        card.style.borderRadius = `${String(radius)}px`;

        const header = document.createElement("header");
        header.className = "overview-koma-header";
        const title = document.createElement("span");
        title.className = "overview-koma-title";
        title.textContent = item.koma.headerPrimary || item.koma.label || item.koma.kind;
        const badge = document.createElement("span");
        badge.className = "overview-koma-badge";
        badge.textContent = item.koma.kind.toUpperCase();
        header.append(title, badge);

        const body = document.createElement("div");
        body.className = "overview-koma-body";

        const cachedImage = cachedSnapshots.get(item.id)?.dataUrl;
        if (cachedImage) {
          const img = document.createElement("img");
          img.className = "overview-koma-still";
          img.src = cachedImage;
          img.alt = title.textContent ?? item.id;
          img.draggable = false;
          body.appendChild(img);
        } else {
          const fallback = document.createElement("div");
          fallback.className = "overview-koma-fallback";
          const icon = document.createElement("div");
          icon.className = "overview-koma-icon";
          icon.textContent = faviconLabelForDetail(
            item.koma.kind,
            item.koma.detail,
            item.koma.label,
          );
          const fallbackTitle = document.createElement("div");
          fallbackTitle.className = "overview-koma-fallback-title";
          fallbackTitle.textContent = title.textContent ?? item.id;
          const fallbackDetail = document.createElement("div");
          fallbackDetail.className = "overview-koma-fallback-detail";
          fallbackDetail.textContent = item.koma.detail || item.koma.headerSecondary || "";
          fallback.append(icon, fallbackTitle, fallbackDetail);
          body.appendChild(fallback);
        }

        card.append(header, body);
        row.appendChild(card);
      }

      world.appendChild(row);
    }

    dropIndicator.hidden = true;
    world.appendChild(dropIndicator);
    applyTransform();
  };

  const currentTarget = (): OverviewCameraState => {
    const vp = currentViewportSize();
    const sheets = latestSnapshot?.sheets ?? [];
    const activeIdx = latestSnapshot?.activeSheetIndex ?? 0;
    const gap = latestSnapshot?.config.defaultGap ?? 10;
    return computeOverviewCameraTarget({
      inOverview,
      sheets,
      activeSheetIndex: activeIdx,
      viewportWidth: vp.width,
      viewportHeight: vp.height,
      scrollLeft: options.scrollLeft(),
      gap,
      scale: targetScale,
      panOffset,
    });
  };

  const tickAnimation = (nowMs: number) => {
    const dtSeconds = lastFrameMs > 0 ? (nowMs - lastFrameMs) / 1000 : 1 / 60;
    lastFrameMs = nowMs;

    const target = currentTarget();
    // When rAF is throttled (e.g. hidden/occluded window at ~1Hz), snap to target
    // instead of clamping dt to 1/15s and stretching a 300ms animation across ~6s.
    const stepped =
      dtSeconds >= 0.25
        ? { state: { ...target }, settled: true }
        : stepOverviewCamera(camera, target, dtSeconds);
    camera = stepped.state;
    applyTransform();

    if (stepped.settled) {
      stopAnimation();
      if (!inOverview) {
        const seq = transitionSeq;
        // Keep the final still on screen through the switch to the live view.
        void bridge
          .setOverviewNativeHidden(false, seq)
          .catch(() => {})
          .then(() => {
            if (seq !== transitionSeq) return undefined;
            leavingOverview = false;
            return applyTransform();
          });
      }
      return;
    }
    animFrameId = window.requestAnimationFrame(tickAnimation);
  };

  const startAnimation = () => {
    if (animFrameId === null) {
      lastFrameMs = 0;
      animFrameId = window.requestAnimationFrame(tickAnimation);
    }
  };

  const beginOverviewEntry = (snapshot: DesktopWorkspaceSnapshot) => {
    const seq = ++transitionSeq;
    leavingOverview = false;
    const vp = currentViewportSize();
    const activeSheet = snapshot.sheets[snapshot.activeSheetIndex];
    camera = {
      t: Math.max(camera.t, 0.005),
      camScale: camera.t > OVERVIEW_RENDER_EPS ? camera.camScale : 1.0,
      camX: camera.t > OVERVIEW_RENDER_EPS ? camera.camX : options.scrollLeft() + vp.width * 0.5,
      camY:
        camera.t > OVERVIEW_RENDER_EPS
          ? camera.camY
          : computeOverviewSheetYTop(snapshot.activeSheetIndex, vp.height) + vp.height * 0.5,
    };
    panOffset = { x: 0, y: 0 };
    const visibleIds = collectVisibleKomaIds(
      activeSheet,
      vp.width,
      options.scrollLeft(),
      snapshot.config.defaultGap,
    );

    const knownRevisions: OverviewRevisions = {};
    for (const [komaId, entry] of cachedSnapshots.entries()) {
      knownRevisions[komaId] = entry.revision;
    }
    const visibleSet = new Set<KomaId>(visibleIds);

    renderWorld();
    void bridge
      .prepareOverview(visibleIds, seq, knownRevisions)
      .then(async (res) => {
        const snapshotEntries = Object.values(res.snapshots);
        // Decode visible stills before hiding the live views so offscreen komas don't block entry.
        await Promise.all(
          snapshotEntries.map(async (entry) => {
            if (!entry.dataUrl || !visibleSet.has(entry.komaId)) return;
            const image = new Image();
            image.src = entry.dataUrl;
            await image.decode().catch(() => {});
          }),
        );
        if (seq !== transitionSeq || !inOverview) {
          return undefined;
        }
        for (const id of res.invalidatedIds) {
          cachedSnapshots.delete(id);
        }
        for (const entry of snapshotEntries) {
          if (entry.dataUrl) {
            cachedSnapshots.set(entry.komaId, {
              dataUrl: entry.dataUrl,
              revision: entry.revision,
            });
          } else {
            cachedSnapshots.delete(entry.komaId);
          }
        }
        return renderWorld();
      })
      .catch(() => {
        // On capture failure, animate the title/icon fallback.
      })
      .then(async () => {
        if (seq !== transitionSeq) return undefined;
        // Give the parent renderer a paint before removing the native child views.
        await new Promise<void>((resolve) => {
          window.requestAnimationFrame(() => window.requestAnimationFrame(() => resolve()));
        });
        if (seq !== transitionSeq) return undefined;
        await bridge.setOverviewNativeHidden(true, seq).catch(() => {});
        return seq === transitionSeq ? startAnimation() : undefined;
      });
  };

  const beginOverviewExit = () => {
    ++transitionSeq;
    leavingOverview = true;
    drag = null;
    panOffset = { x: 0, y: 0 };
    renderWorld();
    startAnimation();
  };

  const onPointerDown = (e: PointerEvent) => {
    if (!inOverview || drag || (e.button !== 0 && e.button !== 2)) return;
    e.preventDefault();
    const hit = e.button === 0 && e.target instanceof Element ? e.target : null;
    const rawKomaId = hit?.closest<HTMLElement>(".overview-koma-card")?.dataset.komaId;
    const rawSheetId = hit?.closest<HTMLElement>(".overview-sheet-row")?.dataset.sheetId;
    drag = {
      pointerId: e.pointerId,
      button: e.button,
      komaId: rawKomaId !== undefined ? KomaId(rawKomaId) : undefined,
      sheetId: rawSheetId !== undefined ? SheetId(rawSheetId) : undefined,
      startX: e.clientX,
      startY: e.clientY,
      startPan: panOffset,
      moved: false,
      dropTarget: null,
    };
    if (e.isTrusted) container.setPointerCapture(e.pointerId);
  };

  const onPointerMove = (e: PointerEvent) => {
    if (!drag || e.pointerId !== drag.pointerId || !latestSnapshot) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (!drag.moved && Math.hypot(dx, dy) <= DRAG_THRESHOLD_PX) return;
    drag.moved = true;
    const vp = currentViewportSize();
    const gap = latestSnapshot.config.defaultGap;
    if (drag.komaId) {
      const rect = container.getBoundingClientRect();
      const pt = screenToWorld(e.clientX - rect.left, e.clientY - rect.top, lastTransform);
      const target = computeOverviewDropTarget(
        pt.x,
        pt.y,
        latestSnapshot.sheets,
        vp.width,
        vp.height,
        gap,
      );
      drag.dropTarget = target;
      const layout = target && rowLayouts.get(target.sheetId);
      dropIndicator.hidden = !layout;
      if (target && layout) {
        const dropX = computeGapX(layout.items, target.insertIndex, gap);
        const topY = computeOverviewSheetYTop(target.sheetIndex, vp.height) + gap;
        dropIndicator.style.left = `${String(dropX)}px`;
        dropIndicator.style.top = `${String(topY)}px`;
        dropIndicator.style.height = `${String(Math.max(vp.height - 2 * gap, 40))}px`;
      }
    } else {
      stopAnimation();
      panOffset = clampOverviewPanOffset(
        {
          x: drag.startPan.x - dx / lastTransform.scale,
          y: drag.startPan.y - dy / lastTransform.scale,
        },
        latestSnapshot.sheets,
        latestSnapshot.activeSheetIndex,
        vp.width,
        vp.height,
        gap,
        targetScale,
      );
      camera = currentTarget();
      applyTransform();
    }
  };

  const cancelDrag = () => {
    drag = null;
    dropIndicator.hidden = true;
    if (renderPending) renderWorld();
  };

  const onPointerUp = (e: PointerEvent) => {
    if (!drag || e.pointerId !== drag.pointerId) return;
    const { moved, button, sheetId, komaId, dropTarget } = drag;
    cancelDrag();
    if (e.type === "pointercancel") return;
    if (!moved) {
      if (button === 0) {
        void dispatch({ op: "exit-overview", sheetId, komaId });
      }
    } else if (komaId && dropTarget) {
      void dispatch({
        op: "move-koma",
        komaId,
        targetSheetId: dropTarget.sheetId,
        targetIndex: dropTarget.insertIndex,
      });
    }
  };

  const onWheel = (e: WheelEvent) => {
    if (!inOverview || !latestSnapshot) {
      return;
    }
    e.preventDefault();
    stopAnimation();
    const vp = currentViewportSize();
    const gap = latestSnapshot.config.defaultGap;
    if (e.ctrlKey || e.metaKey) {
      const rect = container.getBoundingClientRect();
      const factor = Math.exp(-e.deltaY * 0.004);
      const zoomed = zoomOverviewAtPoint({
        nextScale: targetScale * factor,
        pointerX: e.clientX - rect.left,
        pointerY: e.clientY - rect.top,
        lastTransform,
        sheets: latestSnapshot.sheets,
        activeSheetIndex: latestSnapshot.activeSheetIndex,
        viewportWidth: vp.width,
        viewportHeight: vp.height,
        gap,
      });
      targetScale = zoomed.scale;
      panOffset = zoomed.panOffset;
      camera = currentTarget();
      applyTransform();
    } else {
      const inv = 1 / Math.max(lastTransform.scale, 0.05);
      panOffset = clampOverviewPanOffset(
        { x: panOffset.x + e.deltaX * inv, y: panOffset.y + e.deltaY * inv },
        latestSnapshot.sheets,
        latestSnapshot.activeSheetIndex,
        vp.width,
        vp.height,
        gap,
        targetScale,
      );
      camera = currentTarget();
      applyTransform();
    }
  };

  container.addEventListener("pointerdown", onPointerDown);
  container.addEventListener("contextmenu", onContextMenu);
  window.addEventListener("blur", cancelDrag);
  window.addEventListener("pointermove", onPointerMove);
  window.addEventListener("pointerup", onPointerUp);
  window.addEventListener("pointercancel", onPointerUp);
  container.addEventListener("wheel", onWheel, { passive: false });

  const resizeObserver =
    typeof ResizeObserver !== "undefined"
      ? new ResizeObserver(() => {
          if (isRendered() && latestSnapshot) {
            camera = currentTarget();
            renderWorld();
          }
        })
      : null;
  resizeObserver?.observe(viewport);

  return {
    sync(snapshot) {
      const prevSnapshot = latestSnapshot;
      const wasInOverview = inOverview;
      latestSnapshot = snapshot;
      inOverview = snapshot.mode === "overview";

      // Prune images for komas that no longer exist in any sheet.
      const validIds = new Set<KomaId>();
      for (const sheet of snapshot.sheets) {
        for (const koma of sheet.komas) {
          validIds.add(koma.id);
        }
      }
      for (const cachedId of cachedSnapshots.keys()) {
        if (!validIds.has(cachedId)) {
          cachedSnapshots.delete(cachedId);
        }
      }

      if (!wasInOverview && inOverview) {
        beginOverviewEntry(snapshot);
      } else if (wasInOverview && !inOverview) {
        beginOverviewExit();
      } else if (inOverview && didOverviewFocusMove(prevSnapshot, snapshot)) {
        // Match legacy OverviewTransition::Stay: clear manual pan and animate camera to focus.
        panOffset = { x: 0, y: 0 };
        renderWorld();
        startAnimation();
      } else if (isRendered()) {
        renderWorld();
      } else {
        applyTransform();
      }
    },
    isRendered,
    isInOverview: () => inOverview,
    adjustZoom(deltaSteps) {
      if (!inOverview) {
        return;
      }
      targetScale = clampOverviewScale(targetScale + deltaSteps * OVERVIEW_SCALE_STEP);
      startAnimation();
    },
    resetZoom() {
      if (!inOverview) {
        return;
      }
      targetScale = DEFAULT_OVERVIEW_SCALE;
      panOffset = { x: 0, y: 0 };
      startAnimation();
    },
    destroy() {
      stopAnimation();
      container.removeEventListener("pointerdown", onPointerDown);
      container.removeEventListener("contextmenu", onContextMenu);
      window.removeEventListener("blur", cancelDrag);
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", onPointerUp);
      container.removeEventListener("wheel", onWheel);
      resizeObserver?.disconnect();
    },
  };
}
