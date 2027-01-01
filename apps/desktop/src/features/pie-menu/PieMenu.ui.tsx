import { useCallback, useEffect, useMemo, useState } from "preact/hooks";
import type { PieMenuCancelReason, PieMenuOpenPayload } from "../../platform/contract.js";
import {
  MAX_PIE_DEPTH,
  PIE_HUB_RADIUS,
  PIE_RING0_OUTER,
  buildPieRingLayout,
  clampPieCenter,
  computeMaxPieDepth,
  computeMaxPieRadius,
  hitTestPieMenu,
  polarToCartesian,
  resolvePieDigit,
  wedgeSvgPath,
  type PieRingLayout,
  type PieWedgeLayout,
} from "./geometry.shared.js";

export interface PieMenuProps {
  payload: PieMenuOpenPayload | null;
  onPick: (requestId: number, keyPath: string) => void;
  onCancel: (requestId: number, reason: PieMenuCancelReason) => void;
  onCloseLocal: () => void;
}

export function PieMenu({ payload, onPick, onCancel, onCloseLocal }: PieMenuProps) {
  const [openPath, setOpenPath] = useState<PieWedgeLayout[]>([]);
  const [hoveredKeyPath, setHoveredKeyPath] = useState<string | null>(null);

  useEffect(() => {
    setOpenPath([]);
    setHoveredKeyPath(null);
  }, [payload]);

  const center = useMemo(() => {
    if (!payload) return { x: 0, y: 0 };
    const maxRadius = computeMaxPieRadius(computeMaxPieDepth(payload.nodes));
    return clampPieCenter(
      payload.anchorX,
      payload.anchorY,
      payload.viewportWidth,
      payload.viewportHeight,
      maxRadius,
    );
  }, [payload]);

  const rings = useMemo<PieRingLayout[]>(() => {
    if (!payload) return [];
    const result: PieRingLayout[] = [buildPieRingLayout(payload.nodes, 0, "", 0)];
    for (let i = 0; i < openPath.length && i + 1 < MAX_PIE_DEPTH; i += 1) {
      const parent = openPath[i];
      if (!parent?.node.children || parent.node.children.length === 0) break;
      result.push(buildPieRingLayout(parent.node.children, i + 1, parent.keyPath, parent.midAngle));
    }
    return result;
  }, [payload, openPath]);

  const activateWedge = useCallback(
    (depth: number, wedge: PieWedgeLayout) => {
      if (!payload || !wedge.node.enabled) return;
      if (wedge.hasChildren && depth + 1 < MAX_PIE_DEPTH) {
        setOpenPath((prev) => [...prev.slice(0, depth), wedge]);
        setHoveredKeyPath(wedge.keyPath);
        return;
      }
      const reqId = payload.requestId;
      onCloseLocal();
      onPick(reqId, wedge.keyPath);
    },
    [payload, onCloseLocal, onPick],
  );

  useEffect(() => {
    if (!payload) return undefined;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        const reqId = payload.requestId;
        onCloseLocal();
        onCancel(reqId, "escape");
        return;
      }
      if (e.key === "Backspace" && openPath.length > 0) {
        e.preventDefault();
        setOpenPath((prev) => prev.slice(0, -1));
        return;
      }
      if (!e.ctrlKey && !e.metaKey && !e.altKey && e.key >= "1" && e.key <= "9") {
        const digit = Number(e.key);
        const wedge = resolvePieDigit(digit, rings);
        if (wedge) {
          e.preventDefault();
          activateWedge(rings.length - 1, wedge);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [payload, openPath.length, rings, activateWedge, onCancel, onCloseLocal]);

  if (!payload) {
    return <div class="pie-backdrop" hidden />;
  }

  const maxOuter = rings[rings.length - 1]?.outerRadius ?? PIE_RING0_OUTER;
  const size = (maxOuter + 12) * 2;
  const half = size / 2;

  const handlePointerMove = (e: PointerEvent) => {
    const hit = hitTestPieMenu(e.clientX - center.x, e.clientY - center.y, rings);
    if (hit.kind === "wedge") {
      if (hit.wedge.hasChildren && hit.wedge.node.enabled && hit.depth + 1 < MAX_PIE_DEPTH) {
        if (openPath[hit.depth]?.keyPath !== hit.wedge.keyPath) {
          setOpenPath((prev) => [...prev.slice(0, hit.depth), hit.wedge]);
        }
      } else if (hit.depth < openPath.length) {
        setOpenPath((prev) => prev.slice(0, hit.depth));
      }
      if (hoveredKeyPath !== hit.wedge.keyPath) {
        setHoveredKeyPath(hit.wedge.keyPath);
      }
    } else if (hoveredKeyPath !== null) {
      setHoveredKeyPath(null);
    }
  };

  const handleMouseDown = (e: MouseEvent) => {
    if (e.button !== 0 && e.button !== 2) return;
    e.preventDefault();
    const hit = hitTestPieMenu(e.clientX - center.x, e.clientY - center.y, rings);
    if (hit.kind === "hub" || hit.kind === "outside") {
      const reqId = payload.requestId;
      onCloseLocal();
      onCancel(reqId, hit.kind);
      return;
    }
    activateWedge(hit.depth, hit.wedge);
  };

  return (
    <div
      class="pie-backdrop"
      onPointerMove={handlePointerMove}
      onMouseDown={handleMouseDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      <div
        class="pie-canvas"
        style={{
          left: `${String(center.x - half)}px`,
          top: `${String(center.y - half)}px`,
          width: `${String(size)}px`,
          height: `${String(size)}px`,
        }}
      >
        {rings.map((ring) => {
          const innerMask = ring.depth === 0 ? PIE_HUB_RADIUS : ring.innerRadius;
          const mask = `radial-gradient(circle, transparent 0 ${String(innerMask - 1)}px, black ${String(innerMask)}px)`;
          return (
            <div
              key={`glass-${String(ring.depth)}`}
              class="pie-frosted-ring"
              style={{
                width: `${String(ring.outerRadius * 2)}px`,
                height: `${String(ring.outerRadius * 2)}px`,
                left: `${String(half - ring.outerRadius)}px`,
                top: `${String(half - ring.outerRadius)}px`,
                maskImage: mask,
                WebkitMaskImage: mask,
              }}
            />
          );
        })}

        <svg
          viewBox={`${String(-half)} ${String(-half)} ${String(size)} ${String(size)}`}
          class="pie-svg"
        >
          {rings.map((ring) =>
            ring.wedges.map((wedge) => {
              const isHot =
                hoveredKeyPath === wedge.keyPath || openPath[ring.depth]?.keyPath === wedge.keyPath;
              const cls = [
                "pie-wedge",
                isHot ? "is-hot" : "",
                !wedge.node.enabled ? "is-disabled" : "",
              ]
                .filter(Boolean)
                .join(" ");
              return (
                <path
                  key={wedge.keyPath}
                  d={wedgeSvgPath(
                    ring.innerRadius,
                    ring.outerRadius,
                    wedge.startAngle,
                    wedge.endAngle,
                  )}
                  class={cls}
                />
              );
            }),
          )}
          <circle cx={0} cy={0} r={PIE_HUB_RADIUS - 2} class="pie-hub" />
        </svg>

        <div class="pie-hub-label" style={{ left: `${String(half)}px`, top: `${String(half)}px` }}>
          ×
        </div>

        {rings.map((ring) => {
          const isOutermost = ring.depth === rings.length - 1;
          const labelR = (ring.innerRadius + ring.outerRadius) * 0.5;
          return ring.wedges.map((wedge) => {
            const pos = polarToCartesian(labelR, wedge.midAngle);
            const isHot =
              hoveredKeyPath === wedge.keyPath || openPath[ring.depth]?.keyPath === wedge.keyPath;
            const cls = [
              "pie-label",
              isHot ? "is-hot" : "",
              !wedge.node.enabled ? "is-disabled" : "",
            ]
              .filter(Boolean)
              .join(" ");
            return (
              <div
                key={`lbl-${wedge.keyPath}`}
                class={cls}
                style={{
                  left: `${String(half + pos.x)}px`,
                  top: `${String(half + pos.y)}px`,
                }}
              >
                {isOutermost && wedge.index < 9 ? (
                  <span class="pie-digit">{String(wedge.index + 1)}</span>
                ) : null}
                <span>{wedge.hasChildren ? `${wedge.node.label} ›` : wedge.node.label}</span>
              </div>
            );
          });
        })}
      </div>
    </div>
  );
}
