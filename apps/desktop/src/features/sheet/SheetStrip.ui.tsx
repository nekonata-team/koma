import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import type { StripSnapshot } from "../../platform/ipc.js";
import type {
  DesktopCommandRequest,
  DesktopWorkspaceSnapshot,
  KomaId,
} from "../../platform/contract.js";
import {
  KOMA_BORDER_WIDTH,
  DRAG_THRESHOLD_PX,
  HEADER_HEIGHT,
  RESIZE_GUTTER,
  computeDropIndex,
  computeGapX,
  computeResizeWidth,
  computeStripLayout,
  resolveSheetScrollDelta,
  type ResizePreview,
  type StripLayout,
} from "./layout.shared.js";

interface ActiveResizeDrag {
  komaId: KomaId;
  pointerId: number;
  startClientX: number;
  startWidth: number;
  previewWidth: number;
}

interface ActiveReorderDrag {
  komaId: KomaId;
  pointerId: number;
  startClientX: number;
  startClientY: number;
  active: boolean;
  dropIndex: number | null;
}

function failureTitle(reason: string): string {
  if (reason.includes("ERR_CONNECTION_REFUSED")) return "The server refused the connection";
  if (reason.includes("ERR_INTERNET_DISCONNECTED")) return "You’re offline";
  if (reason.includes("ERR_CERT_")) return "The site’s certificate is not valid";
  if (reason.includes("ERR_SSL_")) return "Couldn’t establish a secure connection";
  return "Couldn’t load page";
}

function TerminalHost({
  komaId,
  mountTerminal,
}: {
  komaId: KomaId;
  mountTerminal: (id: KomaId, body: HTMLElement) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (ref.current) {
      mountTerminal(komaId, ref.current);
    }
  }, [komaId, mountTerminal]);
  return <div ref={ref} style={{ width: "100%", height: "100%" }} />;
}

export interface SheetStripProps {
  snapshot: StripSnapshot | null;
  viewportWidth: number;
  dispatch: (req: DesktopCommandRequest) => Promise<void>;
  mountTerminal: (id: KomaId, body: HTMLElement) => void;
  onScrollDelta: (delta: number) => void;
  onWebMenu: (komaId: KomaId) => void;
  onResizePreview?: (komaId: KomaId, width: number | null) => void;
}

export function SheetStrip({
  snapshot,
  viewportWidth,
  dispatch,
  mountTerminal,
  onScrollDelta,
  onWebMenu,
  onResizePreview,
}: SheetStripProps) {
  const viewportRef = useRef<HTMLDivElement>(null);
  const resizeDragRef = useRef<ActiveResizeDrag | null>(null);
  const reorderDragRef = useRef<ActiveReorderDrag | null>(null);
  const latestLayoutRef = useRef<StripLayout | null>(null);
  const latestSnapshotRef = useRef<DesktopWorkspaceSnapshot | null>(snapshot);
  latestSnapshotRef.current = snapshot;

  const [resizePreview, setResizePreview] = useState<ResizePreview | null>(null);
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const [dragClass, setDragClass] = useState<"" | "is-resizing" | "is-reordering">("");

  const capturePointer = (pointerId: number) => {
    try {
      viewportRef.current?.setPointerCapture(pointerId);
    } catch (err: unknown) {
      if (err instanceof DOMException) return;
      throw err;
    }
  };

  const releasePointer = (pointerId: number) => {
    try {
      if (viewportRef.current?.hasPointerCapture(pointerId)) {
        viewportRef.current.releasePointerCapture(pointerId);
      }
    } catch (err: unknown) {
      if (err instanceof DOMException) return;
      throw err;
    }
  };

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return undefined;
    viewport.style.setProperty("--koma-border-width", `${String(KOMA_BORDER_WIDTH)}px`);
    viewport.style.setProperty("--resize-gutter", `${String(RESIZE_GUTTER)}px`);
    viewport.style.setProperty("--koma-header-height", `${String(HEADER_HEIGHT)}px`);

    const onWheel = (e: WheelEvent) => {
      const delta = resolveSheetScrollDelta(
        e.deltaX,
        e.deltaY,
        e.altKey,
        e.deltaMode,
        viewport.clientWidth,
      );
      if (delta !== 0) {
        e.preventDefault();
        onScrollDelta(delta);
      }
    };
    viewport.addEventListener("wheel", onWheel, { passive: false });
    return () => viewport.removeEventListener("wheel", onWheel);
  }, [onScrollDelta]);

  useEffect(() => {
    let resizeRafId: number | null = null;
    const flushResizePreview = () => {
      resizeRafId = null;
      const resizeDrag = resizeDragRef.current;
      if (!resizeDrag) return;
      setResizePreview({ komaId: resizeDrag.komaId, width: resizeDrag.previewWidth });
      onResizePreview?.(resizeDrag.komaId, resizeDrag.previewWidth);
    };

    const onPointerMove = (e: PointerEvent) => {
      const resizeDrag = resizeDragRef.current;
      if (resizeDrag) {
        const nextWidth = computeResizeWidth(
          resizeDrag.startWidth,
          e.clientX - resizeDrag.startClientX,
        );
        if (nextWidth !== resizeDrag.previewWidth) {
          resizeDrag.previewWidth = nextWidth;
          if (resizeRafId === null) {
            resizeRafId = requestAnimationFrame(flushResizePreview);
          }
        }
        return;
      }

      const reorderDrag = reorderDragRef.current;
      const layout = latestLayoutRef.current;
      const viewport = viewportRef.current;
      if (reorderDrag && layout && viewport) {
        const dx = e.clientX - reorderDrag.startClientX;
        const dy = e.clientY - reorderDrag.startClientY;
        if (!reorderDrag.active && Math.hypot(dx, dy) > DRAG_THRESHOLD_PX) {
          reorderDrag.active = true;
          setDragClass("is-reordering");
        }
        if (reorderDrag.active) {
          const rect = viewport.getBoundingClientRect();
          const pointerContentX = e.clientX - rect.left + viewport.scrollLeft;
          const nextDrop = computeDropIndex(layout.items, pointerContentX);
          if (nextDrop !== reorderDrag.dropIndex) {
            reorderDrag.dropIndex = nextDrop;
            setDropIndex(nextDrop);
          }
        }
      }
    };

    const onPointerUp = () => {
      const resizeDrag = resizeDragRef.current;
      if (resizeDrag) {
        if (resizeRafId !== null) {
          cancelAnimationFrame(resizeRafId);
          resizeRafId = null;
        }
        resizeDragRef.current = null;
        releasePointer(resizeDrag.pointerId);
        setDragClass("");
        setResizePreview(null);
        if (Math.abs(resizeDrag.previewWidth - resizeDrag.startWidth) > 0.5) {
          void dispatch({
            op: "set-koma-width",
            komaId: resizeDrag.komaId,
            width: resizeDrag.previewWidth,
          });
        } else {
          onResizePreview?.(resizeDrag.komaId, null);
        }
        return;
      }

      const reorderDrag = reorderDragRef.current;
      if (reorderDrag) {
        reorderDragRef.current = null;
        releasePointer(reorderDrag.pointerId);
        setDragClass("");
        setDropIndex(null);
        const snap = latestSnapshotRef.current;
        const activeSheet = snap?.sheets[snap.activeSheetIndex];
        if (reorderDrag.active && reorderDrag.dropIndex !== null && activeSheet) {
          void dispatch({
            op: "move-koma",
            komaId: reorderDrag.komaId,
            targetSheetId: activeSheet.id,
            targetIndex: reorderDrag.dropIndex,
          });
        }
      }
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerUp);
    window.addEventListener("blur", onPointerUp);
    return () => {
      if (resizeRafId !== null) cancelAnimationFrame(resizeRafId);
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", onPointerUp);
      window.removeEventListener("blur", onPointerUp);
    };
  }, [dispatch, onResizePreview]);

  const sheet = snapshot?.sheets[snapshot.activeSheetIndex];
  const gap = snapshot?.config.defaultGap ?? 10;
  const radius = snapshot?.config.defaultRadius ?? 0;
  const layout = sheet ? computeStripLayout(sheet.komas, viewportWidth, gap, resizePreview) : null;
  latestLayoutRef.current = layout;

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    viewport.style.setProperty("--koma-gap", `${String(gap)}px`);
    viewport.style.setProperty("--koma-radius", `${String(radius)}px`);
  }, [gap, radius]);

  const statuses = new Map(snapshot?.statuses.map((s) => [s.komaId, s.state]));
  const trackWidth = layout ? Math.max(layout.totalWidth, viewportWidth) : 0;

  return (
    <div
      id="sheet-strip-viewport"
      ref={viewportRef}
      aria-label="Sheet strip"
      class={dragClass || undefined}
    >
      <div class="sheet-strip-track" style={{ width: `${String(trackWidth)}px` }}>
        {!layout ? null : layout.items.length === 0 ? (
          <div class="sheet-strip-empty">Empty sheet — add a Terminal or Web koma to begin</div>
        ) : (
          layout.items.map((item) => {
            const status = statuses.get(item.id);
            const web = snapshot?.webHeaders[item.id];
            const isFocused = sheet?.focusedKomaId === item.id;
            return (
              <section
                key={item.id}
                class={isFocused ? "koma-card is-focused" : "koma-card"}
                data-koma-id={item.id}
                style={{
                  left: `${String(item.x)}px`,
                  width: `${String(item.width)}px`,
                  top: `${String(gap)}px`,
                  bottom: `${String(gap)}px`,
                  borderRadius: `${String(radius)}px`,
                }}
              >
                <header
                  class={web?.loading ? "koma-header is-loading" : "koma-header"}
                  onPointerDown={(e) => {
                    if (e.button !== 0 || resizeDragRef.current) return;
                    e.preventDefault();
                    reorderDragRef.current = {
                      komaId: item.id,
                      pointerId: e.pointerId,
                      startClientX: e.clientX,
                      startClientY: e.clientY,
                      active: false,
                      dropIndex: null,
                    };
                    capturePointer(e.pointerId);
                    if (!isFocused) {
                      void dispatch({ op: "focus-koma", komaId: item.id, reveal: false });
                    } else if (snapshot?.mode === "koma-mode" || snapshot?.mode === "width-mode") {
                      void dispatch({ op: "set-input-mode", mode: "content-input" });
                    }
                  }}
                >
                  {status && status !== "idle" && (
                    <span class="status-dot" data-state={status} title={status} />
                  )}
                  <div class="koma-header-titles">
                    <span class="koma-header-primary">
                      {item.koma.headerPrimary || item.koma.label || item.koma.kind}
                    </span>
                    {item.koma.headerSecondary ? (
                      <span class="koma-header-secondary">{item.koma.headerSecondary}</span>
                    ) : null}
                  </div>
                  {web?.vimiumOff && <span class="koma-header-vimium">[Vimium OFF]</span>}
                  {item.koma.kind === "web" && (
                    <button
                      type="button"
                      class="koma-icon-btn web-header-menu"
                      aria-label="Web Koma menu"
                      aria-haspopup="menu"
                      title="Web Koma menu"
                      onPointerDown={(event) => event.stopPropagation()}
                      onClick={() => onWebMenu(item.id)}
                    >
                      ⋯
                    </button>
                  )}
                </header>
                <div
                  class="koma-body"
                  data-koma-id={item.id}
                  data-koma-kind={item.koma.kind}
                  onPointerDown={() => {
                    if (!isFocused) {
                      void dispatch({ op: "focus-koma", komaId: item.id, reveal: false });
                    } else if (snapshot?.mode === "koma-mode" || snapshot?.mode === "width-mode") {
                      void dispatch({ op: "set-input-mode", mode: "content-input" });
                    }
                  }}
                >
                  {item.koma.kind === "terminal" ? (
                    <TerminalHost komaId={item.id} mountTerminal={mountTerminal} />
                  ) : web?.failure ? (
                    <div class="web-load-error">
                      <strong>{failureTitle(web.failure.reason)}</strong>
                      <div class="koma-body-detail">{web.failure.url}</div>
                      <code>{web.failure.reason}</code>
                      <div class="web-load-actions">
                        <button
                          type="button"
                          class="koma-btn koma-btn-primary"
                          onClick={() => void dispatch({ op: "retry-web-load", komaId: item.id })}
                        >
                          Retry
                        </button>
                        <button
                          type="button"
                          class="koma-btn"
                          disabled={!web.failure.canGoBack}
                          onClick={() =>
                            void dispatch({ op: "back-from-web-error", komaId: item.id })
                          }
                        >
                          Back
                        </button>
                      </div>
                    </div>
                  ) : (
                    <div class="koma-body-detail">
                      {item.koma.detail || item.koma.label || item.id}
                    </div>
                  )}
                </div>
                <div
                  class="koma-resize-handle"
                  title="Drag to resize width"
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    e.preventDefault();
                    e.stopPropagation();
                    resizeDragRef.current = {
                      komaId: item.id,
                      pointerId: e.pointerId,
                      startClientX: e.clientX,
                      startWidth: item.width,
                      previewWidth: item.width,
                    };
                    capturePointer(e.pointerId);
                    setDragClass("is-resizing");
                  }}
                />
              </section>
            );
          })
        )}
        {layout && dropIndex !== null ? (
          <div
            class="sheet-drop-indicator"
            style={{
              left: `${String(computeGapX(layout.items, dropIndex, gap))}px`,
              top: `${String(gap)}px`,
              bottom: `${String(gap)}px`,
            }}
          />
        ) : null}
      </div>
    </div>
  );
}
