import {
  MAX_KOMA_WIDTH,
  type SurfaceBounds,
  type CenterFocusedMode,
  type DesktopKomaSnapshot,
  type DesktopWorkspaceSnapshot,
  type KomaId,
} from "../../shared/contract.js";

const DEFAULT_KOMA_WIDTH = 640;
export const MIN_KOMA_WIDTH = 320;
export const MIN_PROPORTIONAL_WIDTH = 200;
export const DRAG_THRESHOLD_PX = 5;
export const HEADER_HEIGHT = 22;
export const KOMA_BORDER_WIDTH = 2;
export const RESIZE_GUTTER = 7;
export const TERMINAL_INSET = 4;

export interface TerminalCellMetrics {
  cellW: number;
  cellH: number;
  dpr: number;
}

export interface TerminalGridSize {
  cols: number;
  rows: number;
  cellPxW: number;
  cellPxH: number;
}

export function computeTerminalGrid(
  width: number,
  height: number,
  metrics: TerminalCellMetrics,
): TerminalGridSize {
  const dpr = Number.isFinite(metrics.dpr) && metrics.dpr > 0 ? metrics.dpr : 1;
  const cellW = Math.max(1, metrics.cellW);
  const cellH = Math.max(1, metrics.cellH);
  return {
    cols: Math.min(512, Math.max(1, Math.floor((width - TERMINAL_INSET * 2) / cellW))),
    rows: Math.min(256, Math.max(1, Math.floor((height - TERMINAL_INSET * 2) / cellH))),
    cellPxW: Math.max(1, Math.round(cellW * dpr)),
    cellPxH: Math.max(1, Math.round(cellH * dpr)),
  };
}

function contentVerticalRange(gap: number, bounds: SurfaceBounds): { y: number; height: number } {
  const y = gap + KOMA_BORDER_WIDTH + HEADER_HEIGHT;
  return { y, height: bounds.height - y - gap - KOMA_BORDER_WIDTH };
}

function itemContentWidth(itemWidth: number): number {
  return itemWidth - 2 * KOMA_BORDER_WIDTH - RESIZE_GUTTER;
}

// The native parent clips horizontally. Keep each child and its PTY grid at full width.
export function computeVisibleContentBounds(
  layout: StripLayout,
  scroll: number,
  gap: number,
  bounds: SurfaceBounds,
) {
  const result = new Map<KomaId, SurfaceBounds>();
  const { y, height } = contentVerticalRange(gap, bounds);
  for (const item of layout.items) {
    const x = item.x + KOMA_BORDER_WIDTH;
    const width = itemContentWidth(item.width);
    if (x >= scroll + bounds.width) break;
    if (x + width > scroll && height > 0)
      result.set(item.id, { x, y, width, height, dpiScale: bounds.dpiScale });
  }
  return result;
}

export function computeWorkspaceContentBounds(
  snapshot: Pick<DesktopWorkspaceSnapshot, "sheets" | "config">,
  bounds: SurfaceBounds,
): Map<KomaId, SurfaceBounds> {
  const result = new Map<KomaId, SurfaceBounds>();
  const gap = snapshot.config.defaultGap;
  const { y, height } = contentVerticalRange(gap, bounds);
  if (height <= 0) return result;
  for (const sheet of snapshot.sheets) {
    const layout = computeStripLayout(sheet.komas, bounds.width, gap);
    for (const item of layout.items) {
      const width = itemContentWidth(item.width);
      if (width <= 0) continue;
      result.set(item.id, {
        x: item.x + KOMA_BORDER_WIDTH,
        y,
        width,
        height,
        dpiScale: bounds.dpiScale,
      });
    }
  }
  return result;
}

export interface KomaLayoutItem {
  id: KomaId;
  x: number;
  width: number;
  endX: number;
  koma: DesktopKomaSnapshot;
}

export interface StripLayout {
  viewportWidth: number;
  usableWidth: number;
  totalWidth: number;
  items: KomaLayoutItem[];
}

export interface ResizePreview {
  komaId: KomaId;
  width: number;
}

function clampKomaWidth(width: number): number {
  if (!Number.isFinite(width)) {
    return DEFAULT_KOMA_WIDTH;
  }
  return Math.min(Math.max(width, MIN_KOMA_WIDTH), MAX_KOMA_WIDTH);
}

export function usableWidth(viewportWidth: number, gap: number): number {
  const safeGap = Math.max(0, gap);
  return Math.max(viewportWidth - 2 * safeGap, MIN_PROPORTIONAL_WIDTH);
}

/** Resolves rendered logical width from fixed, proportional, or maximized sizing. */
export function resolveKomaWidth(
  koma: Pick<DesktopKomaSnapshot, "widthKind" | "widthValue" | "maximized">,
  usable: number,
  gap: number,
): number {
  const safeGap = Math.max(0, gap);
  if (koma.maximized) {
    return Math.max(usable, MIN_PROPORTIONAL_WIDTH);
  }
  if (koma.widthKind === "proportional") {
    const ratio = Math.min(Math.max(koma.widthValue, 0), 1);
    return Math.max(ratio * usable - (1 - ratio) * safeGap, MIN_PROPORTIONAL_WIDTH);
  }
  return clampKomaWidth(koma.widthValue);
}

export function computeStripLayout(
  komas: readonly DesktopKomaSnapshot[],
  viewportWidth: number,
  gap: number,
  resizePreview?: ResizePreview | null,
): StripLayout {
  const safeGap = Math.max(0, gap);
  const usable = usableWidth(viewportWidth, safeGap);
  const items: KomaLayoutItem[] = [];
  let cursorX = safeGap;

  for (const koma of komas) {
    const width =
      resizePreview && resizePreview.komaId === koma.id
        ? clampKomaWidth(resizePreview.width)
        : resolveKomaWidth(koma, usable, safeGap);
    const endX = cursorX + width;
    items.push({
      id: koma.id,
      x: cursorX,
      width,
      endX,
      koma,
    });
    cursorX = endX + safeGap;
  }

  const totalWidth = items.length === 0 ? 0 : cursorX;
  return {
    viewportWidth,
    usableWidth: usable,
    totalWidth,
    items,
  };
}

function maxScrollX(totalWidth: number, viewportWidth: number): number {
  if (viewportWidth <= 1) {
    return 0;
  }
  return Math.max(totalWidth - viewportWidth, 0);
}

/**
 * Computes the minimal horizontal scroll position to reveal `[wantLeft, wantRight]`,
 * returning `null` when already visible (or already covering a narrow viewport).
 */
export function revealScrollX(
  wantLeft: number,
  wantRight: number,
  curX: number,
  viewportWidth: number,
): number | null {
  if (viewportWidth <= 1) {
    return null;
  }
  const span = wantRight - wantLeft;
  if (span >= viewportWidth) {
    if (wantLeft <= curX && curX + viewportWidth <= wantRight) {
      return null;
    }
    if (wantLeft > curX) {
      return wantLeft;
    }
    return wantRight - viewportWidth;
  }
  if (wantLeft < curX) {
    return wantLeft;
  }
  if (wantRight > curX + viewportWidth) {
    return wantRight - viewportWidth;
  }
  return null;
}

function normalizeCenterFocused(raw: string): CenterFocusedMode {
  switch (raw.trim().toLowerCase()) {
    case "always":
      return "always";
    case "on-overflow":
    case "on_overflow":
      return "on-overflow";
    default:
      return "never";
  }
}

export function targetRevealScrollX(
  layout: StripLayout,
  komaId: string,
  curX: number,
  gap: number,
  centerFocused: CenterFocusedMode,
): number | null {
  if (layout.viewportWidth <= 1) {
    return null;
  }
  const item = layout.items.find((s) => s.id === komaId);
  if (!item) {
    return null;
  }
  const safeGap = Math.max(0, gap);
  const maxScroll = maxScrollX(layout.totalWidth, layout.viewportWidth);
  const clampedCur = Math.min(Math.max(curX, 0), maxScroll);
  const wantLeft = Math.max(item.x - safeGap, 0);
  const wantRight = item.endX + safeGap;
  const reveal = revealScrollX(wantLeft, wantRight, clampedCur, layout.viewportWidth);
  const center = Math.min(
    Math.max((item.x + item.endX) * 0.5 - layout.viewportWidth * 0.5, 0),
    maxScroll,
  );

  switch (normalizeCenterFocused(centerFocused)) {
    case "never":
      return reveal === null ? null : Math.min(Math.max(reveal, 0), maxScroll);
    case "always":
      return center;
    case "on-overflow":
    default:
      return reveal === null ? null : center;
  }
}

export function computeDropIndex(
  items: readonly KomaLayoutItem[],
  pointerContentX: number,
): number {
  const index = items.findIndex((item) => pointerContentX < item.x + item.width * 0.5);
  return index === -1 ? items.length : index;
}

export function computeGapX(
  items: readonly KomaLayoutItem[],
  insertIndex: number,
  gap: number,
): number {
  const safeGap = Math.max(0, gap);
  const item = items[Math.max(0, insertIndex)];
  if (!item) return (items.at(-1)?.endX ?? 0) + safeGap * 0.5;
  const x = item.x - safeGap * 0.5;
  return insertIndex <= 0 ? Math.max(x, 0) : x;
}

export function computeResizeWidth(startWidth: number, deltaX: number): number {
  return clampKomaWidth(startWidth + deltaX);
}

export function resolveSheetScrollDelta(
  deltaX: number,
  deltaY: number,
  altKey: boolean,
  deltaMode = 0,
  pageWidth = 800,
): number {
  const scale = deltaMode === 1 ? 32 : deltaMode === 2 ? Math.max(pageWidth, 1) : 1;
  const dx = deltaX * scale;
  const dy = deltaY * scale;
  if (altKey) {
    return Math.abs(dy) >= Math.abs(dx) ? dy : dx;
  }
  return Math.abs(dx) > 0.01 ? dx : 0;
}
