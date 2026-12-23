import {
  MAX_KOMA_WIDTH,
  type SurfaceBounds,
  type CenterFocusedMode,
  type DesktopKomaSnapshot,
} from "../../shared/contract.js";

const DEFAULT_KOMA_WIDTH = 640;
export const MIN_KOMA_WIDTH = 320;
export const MIN_PROPORTIONAL_WIDTH = 200;
export const DRAG_THRESHOLD_PX = 5;
export const HEADER_HEIGHT = 22;
export const CARD_BORDER = 2;
export const RESIZE_GUTTER = 7;

// The native parent clips horizontally. Keep each child and its PTY grid at full width.
export function visibleFrames(
  layout: StripLayout,
  scroll: number,
  gap: number,
  bounds: SurfaceBounds,
) {
  const result = new Map<string, SurfaceBounds>();
  const y = gap + CARD_BORDER + HEADER_HEIGHT;
  const height = bounds.height - y - gap - CARD_BORDER;
  for (const slot of layout.slots) {
    const x = slot.x + CARD_BORDER;
    const width = slot.width - 2 * CARD_BORDER - RESIZE_GUTTER;
    if (x >= scroll + bounds.width) break;
    if (x + width > scroll && height > 0)
      result.set(slot.id, { x, y, width, height, dpiScale: bounds.dpiScale });
  }
  return result;
}

export interface StripSlot {
  id: string;
  x: number;
  width: number;
  endX: number;
  koma: DesktopKomaSnapshot;
}

export interface StripLayout {
  viewportWidth: number;
  usableWidth: number;
  totalWidth: number;
  slots: StripSlot[];
}

export interface ResizePreview {
  komaId: string;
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
  const slots: StripSlot[] = [];
  let cursorX = safeGap;

  for (const koma of komas) {
    const width =
      resizePreview && resizePreview.komaId === koma.id
        ? clampKomaWidth(resizePreview.width)
        : resolveKomaWidth(koma, usable, safeGap);
    const endX = cursorX + width;
    slots.push({
      id: koma.id,
      x: cursorX,
      width,
      endX,
      koma,
    });
    cursorX = endX + safeGap;
  }

  const totalWidth = slots.length === 0 ? 0 : cursorX;
  return {
    viewportWidth,
    usableWidth: usable,
    totalWidth,
    slots,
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
  const slot = layout.slots.find((s) => s.id === komaId);
  if (!slot) {
    return null;
  }
  const safeGap = Math.max(0, gap);
  const maxScroll = maxScrollX(layout.totalWidth, layout.viewportWidth);
  const clampedCur = Math.min(Math.max(curX, 0), maxScroll);
  const wantLeft = Math.max(slot.x - safeGap, 0);
  const wantRight = slot.endX + safeGap;
  const reveal = revealScrollX(wantLeft, wantRight, clampedCur, layout.viewportWidth);
  const center = Math.min(
    Math.max((slot.x + slot.endX) * 0.5 - layout.viewportWidth * 0.5, 0),
    maxScroll,
  );

  switch (normalizeCenterFocused(centerFocused)) {
    case "never":
      return reveal === null ? null : Math.min(Math.max(reveal, 0), maxScroll);
    case "always":
      return center;
  }
  return reveal === null ? null : center;
}

export function computeDropIndex(slots: readonly StripSlot[], pointerContentX: number): number {
  const index = slots.findIndex((slot) => pointerContentX < slot.x + slot.width * 0.5);
  return index === -1 ? slots.length : index;
}

export function computeGapX(slots: readonly StripSlot[], insertIndex: number, gap: number): number {
  const safeGap = Math.max(0, gap);
  if (slots.length === 0) {
    return safeGap * 0.5;
  }
  if (insertIndex <= 0) {
    return Math.max(slots[0]!.x - safeGap * 0.5, 0);
  }
  if (insertIndex >= slots.length) {
    return slots[slots.length - 1]!.endX + safeGap * 0.5;
  }
  return slots[insertIndex]!.x - safeGap * 0.5;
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
