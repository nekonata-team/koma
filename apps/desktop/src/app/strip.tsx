import { render } from "preact";
import { useCallback, useEffect, useLayoutEffect, useMemo, useState } from "preact/hooks";
import { SheetStrip } from "../features/sheet/SheetStrip.ui.js";
import { createTerminalSurfaces } from "../features/terminal/terminal-surface.ui.js";
import type { KomaDesktopApi, StripSnapshot } from "../platform/ipc.js";
import type { DesktopCommandRequest, DesktopConfigSnapshot, KomaId } from "../platform/contract.js";

function applyTheme(config: Pick<DesktopConfigSnapshot, "themeAppearance" | "themeAccent">): void {
  const dark =
    config.themeAppearance === "dark" ||
    (config.themeAppearance === "system" &&
      window.matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  if (config.themeAccent) {
    document.documentElement.style.setProperty("--accent", config.themeAccent);
    document.documentElement.style.setProperty("--border-focused", config.themeAccent);
  } else {
    document.documentElement.style.removeProperty("--accent");
    document.documentElement.style.removeProperty("--border-focused");
  }
}

declare global {
  interface Window {
    komaDesktop: KomaDesktopApi;
  }
}

function StripApp() {
  const [stripState, setStripState] = useState<{
    snapshot: StripSnapshot | null;
    width: number;
    mode: string;
  }>({ snapshot: null, width: 0, mode: "content-input" });

  const surfaces = useMemo(() => createTerminalSurfaces(window.komaDesktop), []);

  useEffect(() => {
    window.komaDesktop.onStrip((state, width, mode) => {
      document.body.dataset.inputMode = mode;
      applyTheme(state.config);
      surfaces.configure(state.config);
      setStripState({ snapshot: state, width, mode });
    });
  }, [surfaces]);

  useLayoutEffect(() => {
    const state = stripState.snapshot;
    if (!state) return;
    const sheet = state.sheets[state.activeSheetIndex];
    surfaces.retain(new Set(sheet?.komas.map((k) => k.id)));
    surfaces.focus(
      stripState.mode === "content-input" &&
        sheet?.komas.some((k) => k.kind === "terminal" && k.id === sheet.focusedKomaId)
        ? (sheet.focusedKomaId ?? undefined)
        : undefined,
    );
  }, [stripState, surfaces]);

  const dispatch = useCallback(async (req: DesktopCommandRequest) => {
    try {
      await window.komaDesktop.executeCommand(req);
    } catch (err: unknown) {
      console.warn("[koma:strip] command failed:", err);
    }
  }, []);

  const mountTerminal = useCallback(
    (id: KomaId, host: HTMLElement) => {
      surfaces.mount(id, host);
    },
    [surfaces],
  );

  const onScrollDelta = useCallback((delta: number) => {
    window.komaDesktop.scrollStrip(delta);
  }, []);

  const onResizePreview = useCallback((komaId: KomaId, width: number | null) => {
    window.komaDesktop.previewResize(komaId, width);
  }, []);

  return (
    <SheetStrip
      snapshot={stripState.snapshot}
      viewportWidth={stripState.width}
      dispatch={dispatch}
      onWebMenu={window.komaDesktop.showWebMenu}
      mountTerminal={mountTerminal}
      onScrollDelta={onScrollDelta}
      onResizePreview={onResizePreview}
    />
  );
}

function mountStrip(): void {
  const root = document.getElementById("workspace-root");
  if (!root) {
    document.body.dataset.ready = "error";
    return;
  }
  render(<StripApp />, root);
}

if (document.readyState === "loading") {
  window.addEventListener("DOMContentLoaded", mountStrip, { once: true });
} else {
  mountStrip();
}
