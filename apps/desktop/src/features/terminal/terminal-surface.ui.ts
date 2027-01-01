import { isValidKomaId, type KomaId } from "../../shared/ids.js";
import { computeTerminalGrid, TERMINAL_INSET } from "../sheet/layout.shared.js";
import type {
  DesktopConfigSnapshot,
  KeyModifiers,
  KomaDesktopApi,
  TerminalFrame,
  TerminalMouseInput,
  TerminalSurfaceAction,
} from "../../platform/contract.js";

const DEFAULT_FONT_SIZE = 13;
const DEFAULT_FAMILY = 'Menlo, Consolas, "DejaVu Sans Mono", monospace';
const inset = TERMINAL_INSET;

export interface TerminalTypography {
  font: string;
  boldFont: string;
  fontSize: number;
  cellH: number;
  baseline: number;
  ligatures: boolean;
  signature: string;
}

function quoteCssFamily(name: string): string {
  return `"${name.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"`;
}

export type TerminalTypographyConfig = Partial<
  Pick<
    DesktopConfigSnapshot,
    | "terminalFontFamily"
    | "terminalFontFamilyBold"
    | "terminalBoldWeight"
    | "terminalFontSize"
    | "terminalCellHeightScale"
    | "terminalCellHeightPixels"
    | "terminalLigatures"
  >
>;

export function resolveTerminalTypography(
  config?: TerminalTypographyConfig,
  metrics?: { ascent?: number; descent?: number },
): TerminalTypography {
  const rawSize = config?.terminalFontSize;
  const fontSize =
    typeof rawSize === "number" && Number.isFinite(rawSize)
      ? Math.min(96, Math.max(6, rawSize))
      : DEFAULT_FONT_SIZE;
  const families = (config?.terminalFontFamily ?? [])
    .map((name) => name.trim())
    .filter((name) => name.length > 0)
    .map(quoteCssFamily);
  const family = families.length > 0 ? `${families.join(", ")}, ${DEFAULT_FAMILY}` : DEFAULT_FAMILY;
  const boldFamilies = (config?.terminalFontFamilyBold ?? [])
    .map((name) => name.trim())
    .filter((name) => name.length > 0)
    .map(quoteCssFamily);
  const boldFamily = boldFamilies.length > 0 ? `${boldFamilies.join(", ")}, ${family}` : family;
  const rawWeight = config?.terminalBoldWeight;
  const boldWeight =
    typeof rawWeight === "number" && Number.isFinite(rawWeight)
      ? Math.min(1000, Math.max(100, Math.round(rawWeight)))
      : "bold";
  const font = `${String(fontSize)}px ${family}`;
  const boldFont = `${String(boldWeight)} ${String(fontSize)}px ${boldFamily}`;
  const ligatures = config?.terminalLigatures !== false;

  const rawScale = config?.terminalCellHeightScale;
  const scale =
    typeof rawScale === "number" && Number.isFinite(rawScale) ? Math.max(0.25, rawScale) : 1.0;
  const rawPixels = config?.terminalCellHeightPixels;
  const pixels = typeof rawPixels === "number" && Number.isFinite(rawPixels) ? rawPixels : 0;

  const hasBox =
    typeof metrics?.ascent === "number" &&
    typeof metrics?.descent === "number" &&
    metrics.ascent + metrics.descent > 0;
  const glyphH = hasBox ? (metrics.ascent ?? 0) + (metrics.descent ?? 0) : fontSize * 1.38;
  const cellH = Math.max(1, Math.round(glyphH * scale + pixels));
  const baseline = hasBox
    ? Math.max(1, Math.round((cellH - glyphH) / 2 + (metrics.ascent ?? 0)))
    : Math.max(1, Math.round(cellH * 0.78));

  return {
    font,
    boldFont,
    fontSize,
    cellH,
    baseline,
    ligatures,
    signature: `${font}|${boldFont}|${String(scale)}|${String(pixels)}|${String(ligatures)}`,
  };
}

export function resolveTerminalImeRect(
  canvasRect: Pick<DOMRectReadOnly, "left" | "top" | "width" | "height">,
  cellW: number,
  typography: Pick<TerminalTypography, "cellH">,
  cursor?: Pick<NonNullable<TerminalFrame["cursor"]>, "col" | "row">,
): { left: number; top: number; width: number; height: number } {
  const rawX = inset + (cursor?.col ?? 0) * cellW;
  const rawY = inset + (cursor?.row ?? 0) * typography.cellH;
  const x =
    canvasRect.width > 0
      ? Math.max(inset, Math.min(rawX, Math.max(inset, canvasRect.width - inset - cellW)))
      : rawX;
  const y =
    canvasRect.height > 0
      ? Math.max(
          inset,
          Math.min(rawY, Math.max(inset, canvasRect.height - inset - typography.cellH)),
        )
      : rawY;
  return {
    left: canvasRect.left + x,
    top: canvasRect.top + y,
    width: Math.max(cellW, canvasRect.width),
    height: typography.cellH,
  };
}

function modifiers(e: MouseEvent | KeyboardEvent): KeyModifiers {
  return { shift: e.shiftKey, control: e.ctrlKey, alt: e.altKey, logo: e.metaKey };
}

interface Surface {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
  cellW: number;
  typography: TerminalTypography;
  zoomFactor: number;
  dpr: number;
  queued: boolean;
  images: Map<string, HTMLCanvasElement>;
  frame?: TerminalFrame;
}

export function createTerminalSurfaces(bridge: KomaDesktopApi) {
  const surfaces = new Map<KomaId, Surface>();
  const pendingFrames = new Map<string, TerminalFrame>();
  let compositorReady = false;
  requestAnimationFrame(() => {
    compositorReady = true;
  });
  let typographyConfig: TerminalTypographyConfig | undefined;
  let lastTypographySignature = resolveTerminalTypography().signature;

  const measureSurface = (ctx: CanvasRenderingContext2D, zoomFactor = 1.0) =>
    measureTerminalTypography(ctx, typographyConfig, zoomFactor);

  const metricsCanvas = document.createElement("canvas");
  const metricsCtx = metricsCanvas.getContext("2d");
  let lastReportedMetrics = "";
  const reportMetrics = () => {
    if (!metricsCtx) return;
    const { cellW, typography } = measureSurface(metricsCtx, 1.0);
    const dpr = window.devicePixelRatio || 1;
    const key = `${String(cellW)}|${String(typography.cellH)}|${String(dpr)}`;
    if (key === lastReportedMetrics) return;
    lastReportedMetrics = key;
    bridge.reportTerminalMetrics({ cellW, cellH: typography.cellH, dpr });
  };
  reportMetrics();
  const input = document.createElement("textarea");
  input.className = "terminal-ime";
  input.setAttribute("aria-label", "Terminal input");
  input.tabIndex = -1;
  input.spellcheck = false;
  input.autocomplete = "off";
  document.body.append(input);
  let focused: KomaId | undefined;
  let composing = false;
  let preedit = "";
  const pressed = new Set<string>();
  const onMac = navigator.platform.startsWith("Mac");
  let lastClick: { id: KomaId; x: number; y: number; time: number; count: number } | null = null;

  const send = (id: KomaId, action: TerminalSurfaceAction) => {
    return bridge.terminalSurface(id, action).catch((err: unknown) => console.warn(err));
  };
  let hoverSeq = 0;
  const resetHover = () => {
    hoverSeq++;
    for (const { canvas } of surfaces.values()) canvas.style.cursor = "text";
  };
  const ensureInputFocus = (s: Surface) => {
    positionIme(s);
    if (document.activeElement !== input) {
      input.focus({ preventScroll: true });
    }
  };
  window.addEventListener("blur", resetHover);
  window.addEventListener("focus", () => {
    const s = focused ? surfaces.get(focused) : undefined;
    if (s) ensureInputFocus(s);
  });
  window.addEventListener("keyup", (e) => {
    if (e.key === (onMac ? "Meta" : "Control")) resetHover();
  });

  const sendFocused = (action: TerminalSurfaceAction) => {
    if (focused) void send(focused, action);
  };

  let lastImeStyle = "";
  const positionIme = ({ canvas, cellW, typography, frame }: Surface, force = false) => {
    const ime = resolveTerminalImeRect(
      canvas.getBoundingClientRect(),
      cellW,
      typography,
      frame?.cursor,
    );
    const key = `${String(ime.left)}|${String(ime.top)}|${String(ime.width)}|${String(ime.height)}|${typography.font}`;
    if (!force && key === lastImeStyle) return;
    lastImeStyle = key;
    input.style.left = `${String(ime.left)}px`;
    input.style.top = `${String(ime.top)}px`;
    input.style.width = `${String(ime.width)}px`;
    input.style.height = `${String(ime.height)}px`;
    input.style.font = typography.font;
    input.style.lineHeight = `${String(typography.cellH)}px`;
    input.scrollTop = 0;
    input.scrollLeft = 0;
  };

  const schedule = (id: KomaId, surface: Surface) => {
    if (surface.queued || !surface.frame) return;
    surface.queued = true;
    requestAnimationFrame(() => {
      surface.queued = false;
      if (!surface.canvas.isConnected || !surface.frame) return;
      draw(surface, id === focused ? preedit : "");
      if (id === focused) positionIme(surface);
    });
  };

  const scheduleComposition = () => {
    const surface = focused ? surfaces.get(focused) : undefined;
    if (surface && focused) schedule(focused, surface);
  };
  const resetComposition = () => {
    composing = false;
    preedit = "";
    input.value = "";
    pressed.clear();
    scheduleComposition();
  };

  input.addEventListener("compositionstart", () => {
    composing = true;
    const surface = focused ? surfaces.get(focused) : undefined;
    if (surface) positionIme(surface, true);
  });
  input.addEventListener("compositionupdate", (e) => {
    preedit = e.data;
    scheduleComposition();
  });
  input.addEventListener("compositionend", (e) => {
    if (composing && e.data) sendFocused({ kind: "text", text: e.data });
    resetComposition();
  });
  input.addEventListener("blur", resetComposition);
  input.addEventListener("input", (event) => {
    if (composing || event.isComposing || event.inputType === "insertCompositionText") return;
    if (input.value) sendFocused({ kind: "text", text: input.value });
    input.value = "";
  });
  input.addEventListener("copy", (e) => {
    e.preventDefault();
    sendFocused({ kind: "copy" });
  });
  input.addEventListener("paste", (e) => {
    e.preventDefault();
    sendFocused({ kind: "paste" });
  });
  input.addEventListener("keydown", (e) => {
    if (composing || e.isComposing || e.keyCode === 229) return;
    if (onMac && e.metaKey && !e.ctrlKey && !e.altKey) {
      if (e.code === "KeyC") {
        e.preventDefault();
        e.stopPropagation();
        sendFocused({ kind: "copy" });
        return;
      }
      if (e.code === "KeyV") {
        e.preventDefault();
        e.stopPropagation();
        sendFocused({ kind: "paste" });
        return;
      }
      if (e.code === "KeyA") {
        e.preventDefault();
        e.stopPropagation();
        sendFocused({ kind: "select-all" });
        return;
      }
    }
    if (e.metaKey || e.key === "Dead" || !e.code) return;
    if (
      !onMac &&
      e.ctrlKey &&
      e.shiftKey &&
      !e.altKey &&
      (e.code === "KeyC" || e.code === "KeyV" || e.code === "KeyA")
    ) {
      e.preventDefault();
      sendFocused({
        kind: e.code === "KeyC" ? "copy" : e.code === "KeyV" ? "paste" : "select-all",
      });
      return;
    }
    if (["Shift", "Control", "Alt", "Meta", "CapsLock"].includes(e.key)) return;
    e.stopPropagation();
    const kittyReportAll = focused ? Boolean(surfaces.get(focused)?.frame?.kittyReportAll) : false;
    const isPlainAscii = /^[ -~]$/.test(e.key);
    const isSingleChar = e.key.length === 1 || Array.from(e.key).length === 1;
    if (
      isSingleChar &&
      ((!e.altKey && !e.ctrlKey && !(kittyReportAll && isPlainAscii)) ||
        e.getModifierState("AltGraph"))
    )
      return;
    e.preventDefault();
    pressed.add(e.code);
    sendFocused({
      kind: "key",
      code: e.code,
      mods: modifiers(e),
      action: e.repeat ? "repeat" : "press",
    });
  });
  input.addEventListener("keyup", (e) => {
    if (pressed.delete(e.code)) {
      sendFocused({ kind: "key", code: e.code, mods: modifiers(e), action: "release" });
    }
  });

  const resize = (id: KomaId, s: Surface, force = false) => {
    const width = s.canvas.clientWidth;
    const height = s.canvas.clientHeight;
    if (!width || !height) return;
    const dpr = window.devicePixelRatio || 1;
    const pxW = Math.round(width * dpr);
    const pxH = Math.round(height * dpr);
    if (!force && pxW === s.canvas.width && pxH === s.canvas.height && dpr === s.dpr) return;
    s.canvas.width = pxW;
    s.canvas.height = pxH;
    s.dpr = dpr;
    s.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    // Repaint immediately so clearing the canvas backing store does not flash blank.
    if (s.frame) {
      draw(s, id === focused ? preedit : "");
      if (id === focused) positionIme(s);
    }
    const grid = computeTerminalGrid(width, height, {
      cellW: s.cellW,
      cellH: s.typography.cellH,
      dpr,
    });
    void send(id, {
      kind: "resize",
      ...grid,
    });
  };
  const observer = new ResizeObserver((entries) => {
    for (const { target } of entries) {
      if (!(target instanceof HTMLCanvasElement)) continue;
      const id = target.dataset.terminalId;
      if (!id || !isValidKomaId(id)) continue;
      const s = surfaces.get(id);
      if (s) resize(id, s);
    }
  });

  // Moving between displays can change backing pixels without changing CSS size.
  const watchResolution = () => {
    const query = window.matchMedia(`(resolution: ${String(window.devicePixelRatio)}dppx)`);
    query.addEventListener(
      "change",
      () => {
        reportMetrics();
        for (const [id, surface] of surfaces) resize(id, surface);
        watchResolution();
      },
      { once: true },
    );
  };
  watchResolution();

  const applyFrame = (id: KomaId, s: Surface, frame: TerminalFrame) => {
    const nextZoom =
      typeof frame.zoomFactor === "number" &&
      Number.isFinite(frame.zoomFactor) &&
      frame.zoomFactor > 0
        ? frame.zoomFactor
        : 1.0;
    if (Math.abs(nextZoom - s.zoomFactor) > 1e-4) {
      s.zoomFactor = nextZoom;
      const measured = measureSurface(s.ctx, nextZoom);
      s.cellW = measured.cellW;
      s.typography = measured.typography;
      resize(id, s, true);
    }
    syncSurfaceImages(s.images, frame);
    // Paint the incoming Sheet before the next compositor callback.
    if (!s.dpr) resize(id, s);
    s.frame = frame;
    if (s.dpr && !compositorReady) {
      draw(s, id === focused ? preedit : "");
      if (id === focused) positionIme(s);
    } else schedule(id, s);
  };

  bridge.onTerminalFrame((id, frame) => {
    const s = surfaces.get(id);
    if (!s) {
      pendingFrames.set(id, frame);
      return;
    }
    applyFrame(id, s, frame);
  });

  bridge.onTerminalScreenshotRequest((requestId, frame) => {
    void renderTerminalFrameToPng(frame, typographyConfig, window.devicePixelRatio || 1)
      .then((png) => bridge.resolveTerminalScreenshot(requestId, { png }))
      .catch((err: unknown) =>
        bridge.resolveTerminalScreenshot(requestId, {
          error: err instanceof Error ? err.message : String(err),
        }),
      );
  });

  return {
    configure(config: DesktopConfigSnapshot) {
      const next = resolveTerminalTypography(config);
      if (next.signature === lastTypographySignature) return;
      typographyConfig = config;
      lastTypographySignature = next.signature;
      reportMetrics();
      for (const [id, surface] of surfaces) {
        const measured = measureSurface(surface.ctx, surface.zoomFactor);
        surface.cellW = measured.cellW;
        surface.typography = measured.typography;
        surface.canvas.style.fontFeatureSettings = measured.typography.ligatures
          ? ""
          : '"liga" 0, "calt" 0';
        resize(id, surface, true);
        schedule(id, surface);
      }
    },
    mount(id: KomaId, body: HTMLElement) {
      let s = surfaces.get(id);
      if (!s) {
        const canvas = document.createElement("canvas");
        canvas.dataset.terminalId = id;
        canvas.setAttribute("aria-label", "Terminal");
        const ctx = canvas.getContext("2d", { alpha: false });
        if (!ctx) return;
        const measured = measureSurface(ctx, 1.0);
        const surface: Surface = {
          canvas,
          ctx,
          cellW: measured.cellW,
          typography: measured.typography,
          zoomFactor: 1.0,
          dpr: 0,
          queued: false,
          images: new Map(),
        };
        surfaces.set(id, surface);
        s = surface;
        observer.observe(canvas);
        const pointer = (e: PointerEvent, action: TerminalMouseInput["action"], taps = 1) => {
          const rect = canvas.getBoundingClientRect();
          const dpr = surface.dpr || 1;
          const px = (n: number) => Math.max(0, Math.round(n * dpr));
          const button =
            action === "motion"
              ? e.buttons & 1
                ? "left"
                : e.buttons & 4
                  ? "middle"
                  : e.buttons & 2
                    ? "right"
                    : undefined
              : e.button === 0
                ? "left"
                : e.button === 1
                  ? "middle"
                  : e.button === 2
                    ? "right"
                    : undefined;
          const response = send(id, {
            kind: "mouse",
            input: {
              x: px(e.clientX - rect.left - inset),
              y: px(e.clientY - rect.top - inset),
              widthPx: px(rect.width),
              heightPx: px(rect.height),
              cellWidthPx: px(surface.cellW),
              cellHeightPx: px(surface.typography.cellH),
              action,
              button,
              mods: modifiers(e),
              anyButtonPressed: e.buttons !== 0,
            },
            taps,
            clientX: e.clientX,
            clientY: e.clientY,
          });
          const seq = ++hoverSeq;
          if (action === "motion" && !e.buttons && (onMac ? e.metaKey : e.ctrlKey)) {
            void response.then((cursor) => {
              if (seq === hoverSeq) canvas.style.cursor = cursor || "text";
              return undefined;
            });
          } else canvas.style.cursor = "text";
        };
        canvas.style.cursor = "text";
        canvas.style.fontFeatureSettings = measured.typography.ligatures
          ? ""
          : '"liga" 0, "calt" 0';
        canvas.addEventListener("pointerleave", resetHover);
        canvas.addEventListener("contextmenu", (e) => e.preventDefault());
        canvas.addEventListener("pointerdown", (e) => {
          e.preventDefault();
          canvas.setPointerCapture(e.pointerId);
          if (id === focused) {
            ensureInputFocus(surface);
          } else if (document.activeElement !== input) {
            input.focus({ preventScroll: true });
          }
          let taps = 1;
          if (e.button === 0) {
            const now = e.timeStamp || Date.now();
            if (
              lastClick &&
              lastClick.id === id &&
              now - lastClick.time <= 400 &&
              Math.hypot(e.clientX - lastClick.x, e.clientY - lastClick.y) <= 6
            ) {
              taps = (lastClick.count % 3) + 1;
            }
            lastClick = { id, x: e.clientX, y: e.clientY, time: now, count: taps };
          } else {
            lastClick = null;
          }
          pointer(e, "press", taps);
        });
        canvas.addEventListener("pointermove", (e) => pointer(e, "motion"));
        canvas.addEventListener("pointerup", (e) => pointer(e, "release"));
        canvas.addEventListener(
          "wheel",
          (e) => {
            if (e.ctrlKey && !e.altKey) {
              e.preventDefault();
              e.stopPropagation();
              const scale = Math.exp(-e.deltaY * 0.01);
              if (Number.isFinite(scale) && scale > 0) {
                void send(id, { kind: "pinch-zoom", scale });
              }
              return;
            }
            if (Math.abs(e.deltaX) >= Math.abs(e.deltaY) || e.shiftKey || e.altKey) return;
            e.preventDefault();
            e.stopPropagation();
            const lines =
              e.deltaMode === WheelEvent.DOM_DELTA_PIXEL
                ? e.deltaY / surface.typography.cellH
                : e.deltaY;
            const rect = canvas.getBoundingClientRect();
            const dpr = surface.dpr || 1;
            const px = (n: number) => Math.max(0, Math.round(n * dpr));
            void send(id, {
              kind: "scroll",
              lines: Math.max(-100, Math.min(100, Math.sign(lines) * Math.ceil(Math.abs(lines)))),
              x: px(e.clientX - rect.left - inset),
              y: px(e.clientY - rect.top - inset),
            });
          },
          { passive: false },
        );
      }
      body.append(s.canvas);
      const pending = pendingFrames.get(id);
      if (pending) {
        pendingFrames.delete(id);
        applyFrame(id, s, pending);
      }
      if (id === focused) {
        ensureInputFocus(s);
      }
    },
    retain(ids: ReadonlySet<string>) {
      for (const [id, { canvas }] of surfaces) {
        if (ids.has(id)) continue;
        observer.unobserve(canvas);
        canvas.remove();
        surfaces.delete(id);
      }
      for (const id of pendingFrames.keys()) {
        if (!ids.has(id)) pendingFrames.delete(id);
      }
    },
    focus(id: KomaId | undefined) {
      const prev = focused;
      focused = id;
      if (id === undefined) {
        if (prev !== undefined && document.activeElement === input) input.blur();
        return;
      }
      const s = surfaces.get(id);
      if (!s) return;
      if (prev !== id || document.activeElement !== input) {
        ensureInputFocus(s);
      } else {
        positionIme(s);
      }
    },
  };
}

function syncSurfaceImages(cache: Map<string, HTMLCanvasElement>, frame: TerminalFrame) {
  for (const img of frame.images ?? []) {
    if (img.width <= 0 || img.height <= 0) continue;
    const expected = img.width * img.height * 4;
    if (img.rgba.byteLength < expected) continue;
    const offscreen = document.createElement("canvas");
    offscreen.width = img.width;
    offscreen.height = img.height;
    const offCtx = offscreen.getContext("2d");
    if (!offCtx) continue;
    const clamped = new Uint8ClampedArray(expected);
    clamped.set(img.rgba.subarray(0, expected));
    offCtx.putImageData(new ImageData(clamped, img.width, img.height), 0, 0);
    cache.set(img.key, offscreen);
  }
  const placements = frame.imagePlacements ?? [];
  if (placements.length === 0) {
    cache.clear();
    return;
  }
  const active = new Set(placements.map((p) => p.key));
  for (const key of cache.keys()) {
    if (!active.has(key)) cache.delete(key);
  }
}

function measureTerminalTypography(
  ctx: CanvasRenderingContext2D,
  typographyConfig?: TerminalTypographyConfig,
  zoomFactor = 1.0,
) {
  const effectiveZoom =
    typeof zoomFactor === "number" && Number.isFinite(zoomFactor) && zoomFactor > 0
      ? zoomFactor
      : 1.0;
  const scaledConfig =
    effectiveZoom === 1.0
      ? typographyConfig
      : {
          ...typographyConfig,
          terminalFontSize:
            (typographyConfig?.terminalFontSize ?? DEFAULT_FONT_SIZE) * effectiveZoom,
        };
  const base = resolveTerminalTypography(scaledConfig);
  ctx.font = base.font;
  const measured = ctx.measureText("M");
  const typography = resolveTerminalTypography(scaledConfig, {
    ascent: measured.fontBoundingBoxAscent,
    descent: measured.fontBoundingBoxDescent,
  });
  const cellW = Math.max(1, Math.ceil(measured.width));
  return { cellW, typography };
}

function drawImageLayer(
  ctx: CanvasRenderingContext2D,
  frame: TerminalFrame,
  images: ReadonlyMap<string, HTMLCanvasElement>,
  layer: "below-bg" | "below-text" | "above-text",
  x: (col: number) => number,
  y: (row: number) => number,
) {
  const placements = frame.imagePlacements;
  if (!placements.length) return;
  for (const pl of placements) {
    if (pl.layer !== layer || pl.width <= 0 || pl.height <= 0 || pl.uvW <= 0 || pl.uvH <= 0) {
      continue;
    }
    const img = images.get(pl.key);
    if (!img) continue;
    ctx.drawImage(
      img,
      pl.uvX * img.width,
      pl.uvY * img.height,
      pl.uvW * img.width,
      pl.uvH * img.height,
      x(pl.col) + pl.offsetX,
      y(pl.row) + pl.offsetY,
      pl.width,
      pl.height,
    );
  }
}

function drawUnderline(
  ctx: CanvasRenderingContext2D,
  kind: TerminalFrame["decorations"][number]["underline"],
  x: number,
  y: number,
  width: number,
  color: string,
) {
  ctx.fillStyle = color;
  ctx.strokeStyle = color;
  switch (kind) {
    case "single":
      ctx.fillRect(x, y, width, 1);
      return;
    case "double":
      ctx.fillRect(x, y - 1, width, 1);
      ctx.fillRect(x, y + 1, width, 1);
      return;
    case "dotted":
      for (let px = x; px < x + width; px += 3) {
        ctx.fillRect(px, y, Math.min(1.5, x + width - px), 1);
      }
      return;
    case "dashed":
      for (let px = x; px < x + width; px += 6) {
        ctx.fillRect(px, y, Math.min(4, x + width - px), 1);
      }
      return;
    case "curly": {
      ctx.beginPath();
      const amp = 1.5;
      const step = 3;
      for (let offset = 0; offset <= width; offset += step) {
        const px = x + Math.min(offset, width);
        const py = y + ((Math.floor(offset / step) % 2 === 0 ? -1 : 1) * amp) / 2;
        if (offset === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.lineWidth = 1;
      ctx.stroke();
      return;
    }
    case "none":
      return;
  }
}

interface TerminalFrameLayout {
  width: number;
  height: number;
  cellW: number;
  typography: TerminalTypography;
}

function drawTerminalFrame(
  ctx: CanvasRenderingContext2D,
  frame: TerminalFrame,
  layout: TerminalFrameLayout,
  images: ReadonlyMap<string, HTMLCanvasElement>,
  preedit = "",
) {
  const { width, height, cellW, typography } = layout;
  const { font, boldFont, cellH, baseline } = typography;
  const x = (col: number) => inset + col * cellW;
  const y = (row: number) => inset + row * cellH;
  ctx.fillStyle = frame.background;
  ctx.fillRect(0, 0, width, height);
  drawImageLayer(ctx, frame, images, "below-bg", x, y);
  for (const run of frame.backgrounds) {
    ctx.fillStyle = run.color;
    ctx.fillRect(x(run.startCol), y(run.row), (run.endCol - run.startCol) * cellW, cellH);
  }
  drawImageLayer(ctx, frame, images, "below-text", x, y);
  const c = frame.cursor;
  const block = c?.visible && c.shape === "block" ? c : undefined;
  if (block) {
    ctx.fillStyle = block.color;
    ctx.fillRect(x(block.col), y(block.row), block.columns * cellW, cellH);
  }
  ctx.textBaseline = "alphabetic";
  let lastFont = "";
  for (const glyph of frame.glyphs) {
    const baseFont = glyph.bold ? boldFont : font;
    const nextFont = glyph.italic ? `italic ${baseFont}` : baseFont;
    if (nextFont !== lastFont) ctx.font = lastFont = nextFont;
    ctx.fillStyle =
      block && block.row === glyph.row && block.col === glyph.col ? frame.background : glyph.color;
    ctx.fillText(glyph.text, x(glyph.col), y(glyph.row) + baseline);
  }
  for (const d of frame.decorations) {
    const dx = x(d.col);
    const dy = y(d.row);
    const dw = d.columns * cellW;
    if (d.underline !== "none") {
      drawUnderline(ctx, d.underline, dx, dy + cellH - 2, dw, d.color);
    }
    ctx.fillStyle = d.color;
    if (d.strikethrough) ctx.fillRect(dx, dy + Math.round(cellH * 0.5), dw, 1);
    if (d.overline) ctx.fillRect(dx, dy, dw, 1);
  }
  drawImageLayer(ctx, frame, images, "above-text", x, y);
  if (!c) return;
  const cursorWidth = c.columns * cellW;
  const cx = x(c.col);
  const cy = y(c.row);
  if (c.visible) {
    ctx.fillStyle = c.color;
    if (c.shape === "bar") ctx.fillRect(cx, cy, 2, cellH);
    else if (c.shape === "underline") ctx.fillRect(cx, cy + cellH - 2, cursorWidth, 2);
    else if (c.shape === "hollow") {
      ctx.strokeStyle = c.color;
      ctx.strokeRect(cx + 0.5, cy + 0.5, cursorWidth - 1, cellH - 1);
    }
  }
  if (preedit) {
    ctx.font = font;
    const w = ctx.measureText(preedit).width;
    const px = Math.max(inset, Math.min(cx, width - inset - w));
    ctx.fillStyle = frame.background;
    ctx.fillRect(px, cy, w, cellH);
    ctx.fillStyle = c.color;
    ctx.fillText(preedit, px, cy + baseline);
    ctx.fillRect(px, cy + cellH - 1, w, 1);
  }
}

async function renderTerminalFrameToPng(
  frame: TerminalFrame,
  typographyConfig?: TerminalTypographyConfig,
  dpr = 1,
): Promise<Uint8Array> {
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) {
    throw new Error("Offscreen terminal canvas unavailable");
  }
  const { cellW, typography } = measureTerminalTypography(ctx, typographyConfig, frame.zoomFactor);
  const width = inset * 2 + Math.max(1, frame.cols) * cellW;
  const height = inset * 2 + Math.max(1, frame.rows) * typography.cellH;
  const scale = Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  const images = new Map<string, HTMLCanvasElement>();
  syncSurfaceImages(images, frame);
  drawTerminalFrame(ctx, frame, { width, height, cellW, typography }, images, "");
  const blob = await new Promise<Blob>((resolve, reject) => {
    canvas.toBlob((out) => {
      if (out) resolve(out);
      else reject(new Error("Failed to encode terminal screenshot PNG"));
    }, "image/png");
  });
  return new Uint8Array(await blob.arrayBuffer());
}

function draw(s: Surface, preedit: string) {
  const frame = s.frame;
  if (!frame) return;
  drawTerminalFrame(
    s.ctx,
    frame,
    {
      width: s.canvas.clientWidth,
      height: s.canvas.clientHeight,
      cellW: s.cellW,
      typography: s.typography,
    },
    s.images,
    preedit,
  );
}
