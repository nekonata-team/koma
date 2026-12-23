import type { PieMenuNode } from "../../shared/contract.js";

export const PIE_HUB_RADIUS = 30;
export const PIE_RING0_OUTER = 96;
const PIE_RING_WIDTH = 64;
const PIE_RING_GAP = 4;
export const PIE_EDGE_MARGIN = 6;
export const MAX_PIE_DEPTH = 3;

const TAU = Math.PI * 2;

export interface PieWedgeLayout {
  index: number;
  node: PieMenuNode;
  keyPath: string;
  startAngle: number;
  endAngle: number;
  midAngle: number;
  hasChildren: boolean;
}

export interface PieRingLayout {
  depth: number;
  innerRadius: number;
  outerRadius: number;
  startAngle: number;
  totalSpan: number;
  wedges: PieWedgeLayout[];
}

export type PieHitResult =
  | { kind: "wedge"; depth: number; wedge: PieWedgeLayout }
  | { kind: "hub" }
  | { kind: "outside" };

export function computeMaxPieDepth(nodes: readonly PieMenuNode[]): number {
  let maxDepth = 1;
  for (const node of nodes) {
    if (node.children && node.children.length > 0) {
      maxDepth = Math.max(maxDepth, 1 + computeMaxPieDepth(node.children));
    }
  }
  return Math.min(MAX_PIE_DEPTH, maxDepth);
}

function ringRadiiForDepth(depth: number): { innerRadius: number; outerRadius: number } {
  if (depth <= 0) {
    return { innerRadius: PIE_HUB_RADIUS, outerRadius: PIE_RING0_OUTER };
  }
  const innerRadius =
    PIE_RING0_OUTER + PIE_RING_GAP + (depth - 1) * (PIE_RING_WIDTH + PIE_RING_GAP);
  return {
    innerRadius,
    outerRadius: innerRadius + PIE_RING_WIDTH,
  };
}

export function computeMaxPieRadius(depthCount: number): number {
  const clamped = Math.max(1, Math.min(MAX_PIE_DEPTH, depthCount));
  return ringRadiiForDepth(clamped - 1).outerRadius;
}

export function clampPieCenter(
  anchorX: number,
  anchorY: number,
  viewportWidth: number,
  viewportHeight: number,
  maxRadius: number,
): { x: number; y: number } {
  const pad = maxRadius + PIE_EDGE_MARGIN;
  const clampAxis = (want: number, size: number): number => {
    if (size <= pad * 2) {
      return size / 2;
    }
    return Math.min(size - pad, Math.max(pad, want));
  };
  return {
    x: clampAxis(anchorX, viewportWidth),
    y: clampAxis(anchorY, viewportHeight),
  };
}

function normalizeAngle(angle: number): number {
  const wrapped = angle % TAU;
  return wrapped < 0 ? wrapped + TAU : wrapped;
}

function angleInArc(angle: number, start: number, span: number): boolean {
  if (span >= TAU - 1e-6) {
    return true;
  }
  const delta = normalizeAngle(angle - start);
  return delta >= 0 && delta <= span;
}

export function buildPieRingLayout(
  nodes: readonly PieMenuNode[],
  depth: number,
  parentKeyPath: string,
  centerAngle: number,
): PieRingLayout {
  const { innerRadius, outerRadius } = ringRadiiForDepth(depth);
  const count = Math.max(1, nodes.length);
  const totalSpan =
    depth === 0 ? TAU : Math.min(TAU * 0.78, Math.max(Math.PI * 0.36, count * 0.44));
  const startAngle = depth === 0 ? -TAU / (count * 2) : centerAngle - totalSpan / 2;
  const step = totalSpan / count;

  const wedges: PieWedgeLayout[] = nodes.map((node, index) => {
    const wedgeStart = startAngle + index * step;
    const wedgeEnd = wedgeStart + step;
    const keyPath = parentKeyPath ? `${parentKeyPath}/${node.key}` : node.key;
    return {
      index,
      node,
      keyPath,
      startAngle: wedgeStart,
      endAngle: wedgeEnd,
      midAngle: wedgeStart + step / 2,
      hasChildren: Boolean(node.children && node.children.length > 0),
    };
  });

  return {
    depth,
    innerRadius,
    outerRadius,
    startAngle,
    totalSpan,
    wedges,
  };
}

export function hitTestPieMenu(
  dx: number,
  dy: number,
  rings: readonly PieRingLayout[],
): PieHitResult {
  const r = Math.hypot(dx, dy);
  if (r < PIE_HUB_RADIUS) {
    return { kind: "hub" };
  }
  const angle = Math.atan2(dx, -dy);
  for (let i = rings.length - 1; i >= 0; i -= 1) {
    const ring = rings[i]!;
    if (r >= ring.innerRadius && r <= ring.outerRadius) {
      if (!angleInArc(angle, ring.startAngle, ring.totalSpan)) {
        continue;
      }
      for (const wedge of ring.wedges) {
        const span = wedge.endAngle - wedge.startAngle;
        if (angleInArc(angle, wedge.startAngle, span)) {
          return { kind: "wedge", depth: ring.depth, wedge };
        }
      }
    }
  }
  return { kind: "outside" };
}

export function resolvePieDigit(
  digit: number,
  rings: readonly PieRingLayout[],
): PieWedgeLayout | null {
  if (digit < 1 || digit > 9 || rings.length === 0) {
    return null;
  }
  const outermost = rings[rings.length - 1]!;
  const wedge = outermost.wedges[digit - 1];
  if (!wedge || !wedge.node.enabled) {
    return null;
  }
  return wedge;
}

export function polarToCartesian(
  r: number,
  angleClockwiseFromUp: number,
): { x: number; y: number } {
  return {
    x: Math.sin(angleClockwiseFromUp) * r,
    y: -Math.cos(angleClockwiseFromUp) * r,
  };
}

export function wedgeSvgPath(
  innerR: number,
  outerR: number,
  startAngle: number,
  endAngle: number,
): string {
  const gapRad = 0.018;
  const a0 = startAngle + gapRad;
  const a1 = endAngle - gapRad;
  if (a1 <= a0) {
    return "";
  }
  const largeArc = a1 - a0 > Math.PI ? 1 : 0;
  const p0 = polarToCartesian(outerR, a0);
  const p1 = polarToCartesian(outerR, a1);
  const p2 = polarToCartesian(innerR, a1);
  const p3 = polarToCartesian(innerR, a0);
  return [
    `M ${p0.x.toFixed(2)} ${p0.y.toFixed(2)}`,
    `A ${outerR} ${outerR} 0 ${largeArc} 1 ${p1.x.toFixed(2)} ${p1.y.toFixed(2)}`,
    `L ${p2.x.toFixed(2)} ${p2.y.toFixed(2)}`,
    `A ${innerR} ${innerR} 0 ${largeArc} 0 ${p3.x.toFixed(2)} ${p3.y.toFixed(2)}`,
    "Z",
  ].join(" ");
}
