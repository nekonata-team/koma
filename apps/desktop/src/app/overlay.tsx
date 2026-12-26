import { render } from "preact";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import {
  AuthPromptModal,
  WebPromptModal,
  ConfirmCloseSheetDialog,
  DisplayMediaPromptModal,
  ShortcutsHelpModal,
  Toaster,
} from "../features/overlays/Dialogs.ui.js";
import {
  DrawerOverlay,
  NotificationsOverlay,
  StatusOverlay,
} from "../features/overlays/ListOverlays.ui.js";
import {
  createOverviewController,
  type OverviewController,
} from "../features/overview/overview.ui.js";
import {
  Palette,
  type PalettePromptContext,
  type PalettePromptRequest,
} from "../features/palette/Palette.ui.js";
import { SheetOverlay } from "../features/sheet/SheetOverlay.ui.js";
import {
  closeOverlayState,
  createInputRouterState,
  currentInputTarget,
  openOverlayState,
  routeKeyInput,
  type InputModeKind,
  type OverlayKind,
} from "../features/workspace/input-router.shared.js";
import type {
  AuthPromptUI,
  DisplayMediaPromptUI,
  OverlaySnapshot,
  WebPromptUI,
} from "../platform/ipc.js";
import type {
  DesktopCommandRequest,
  DesktopConfirmCloseSheet,
  DesktopWorkspaceSnapshot,
  KomaDesktopApi,
  SheetId,
} from "../shared/contract.js";

declare global {
  interface Window {
    komaDesktop: KomaDesktopApi;
  }
}

function OverlayApp() {
  const [snapshot, setSnapshot] = useState<DesktopWorkspaceSnapshot | null>(null);
  const [activeOverlay, setActiveOverlay] = useState<OverlayKind>("none");
  const [mode, setMode] = useState<InputModeKind>("content-input");
  const [pendingConfirm, setPendingConfirm] = useState<DesktopConfirmCloseSheet | null>(null);
  const [webPrompt, setWebPrompt] = useState<WebPromptUI | null>(null);
  const [authQueue, setAuthQueue] = useState<AuthPromptUI[]>([]);
  const [displayMediaQueue, setDisplayMediaQueue] = useState<DisplayMediaPromptUI[]>([]);
  const authPrompt = authQueue[0] ?? null;
  const displayMediaPrompt = displayMediaQueue[0] ?? null;
  // A synchronous Web prompt must resolve before a Sheet can check that page for unsaved changes.
  const frontDialog = webPrompt ?? authPrompt ?? displayMediaPrompt ?? pendingConfirm;
  const dialogOpen = frontDialog !== null;
  const [toastSize, setToastSize] = useState({ width: 0, height: 0 });
  const [overviewVisible, setOverviewVisible] = useState(false);
  const [promptRequest, setPromptRequest] = useState<PalettePromptRequest | null>(null);

  const viewportRef = useRef<HTMLDivElement>(null);
  const overviewElRef = useRef<HTMLDivElement>(null);
  const overviewRef = useRef<OverviewController | null>(null);
  const overviewXRef = useRef(0);
  const promptSeqRef = useRef(0);
  const openOverlaySeqRef = useRef(0);
  const routerRef = useRef(createInputRouterState("content-input"));
  const snapshotRef = useRef<DesktopWorkspaceSnapshot | null>(null);
  const dialogOpenRef = useRef(false);
  const workspaceFocus = useRef<HTMLElement>(null);
  snapshotRef.current = snapshot;
  dialogOpenRef.current = dialogOpen;

  // Keep routerRef synchronized with React state so routeKeyInput sees authoritative values.
  routerRef.current.activeOverlay = activeOverlay;
  routerRef.current.mode = mode;

  const showToast = useCallback((message: string) => {
    window.komaDesktop.showToast(message);
  }, []);

  const failedWebUrls = useRef<Record<string, string>>({});
  const applySnapshot = useCallback((next: OverlaySnapshot) => {
    if (next.failedWebUrls) failedWebUrls.current = next.failedWebUrls;
    snapshotRef.current = next;
    const dark =
      next.config.themeAppearance === "dark" ||
      (next.config.themeAppearance === "system" &&
        window.matchMedia("(prefers-color-scheme: dark)").matches);
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    if (next.config.themeAccent) {
      document.documentElement.style.setProperty("--accent", next.config.themeAccent);
      document.documentElement.style.setProperty("--border-focused", next.config.themeAccent);
    } else {
      document.documentElement.style.removeProperty("--accent");
      document.documentElement.style.removeProperty("--border-focused");
    }
    setSnapshot(next);
    setPendingConfirm((confirm) =>
      confirm && next.sheets.some((sheet) => sheet.id === confirm.sheetId) ? confirm : null,
    );
    if (
      (routerRef.current.mode !== "width-mode" || next.mode === "overview") &&
      (next.mode === "content-input" || next.mode === "koma-mode" || next.mode === "overview")
    ) {
      routerRef.current.mode = next.mode;
      setMode(next.mode);
    }
    overviewRef.current?.sync(next);
  }, []);

  const dispatch = useCallback(
    async (req: DesktopCommandRequest) => {
      try {
        const result = await window.komaDesktop.executeCommand(req);
        applySnapshot(result.snapshot);
        if (result.toast) showToast(result.toast);
        if (result.confirmCloseSheet) setPendingConfirm(result.confirmCloseSheet);
      } catch (err: unknown) {
        showToast(err instanceof Error ? err.message : String(err));
      }
    },
    [applySnapshot, showToast],
  );

  // Derived surface state synced to Main (SheetStack) and DOM datasets in one place.
  useLayoutEffect(() => {
    const target = currentInputTarget(routerRef.current);
    document.body.dataset.inputTarget = target;
    document.body.dataset.inputMode = mode;
    void window.komaDesktop.setOverlay({
      modal: activeOverlay !== "none" || dialogOpen,
      overview: overviewVisible || mode === "overview",
      widthMode: mode === "width-mode",
      toastWidth: toastSize.width,
      toastHeight: toastSize.height,
    });
  }, [activeOverlay, mode, dialogOpen, overviewVisible, toastSize]);

  useLayoutEffect(() => {
    if (!dialogOpen) workspaceFocus.current?.focus({ preventScroll: true });
  }, [dialogOpen]);

  const getPromptContext = useCallback((): PalettePromptContext => {
    const snap = snapshotRef.current;
    const sheet = snap?.sheets[snap.activeSheetIndex];
    const koma = sheet?.komas.find((k) => k.id === sheet.focusedKomaId);
    return {
      focusedKomaId: koma?.id,
      focusedKomaKind: koma?.kind,
      focusedKomaLabel: koma?.label,
      focusedWebUrl:
        koma?.kind === "web" ? (failedWebUrls.current[koma.id] ?? koma.detail) : undefined,
      activeSheetId: sheet?.id,
      activeSheetLabel: sheet?.label,
    };
  }, []);

  const openPalettePrompt = useCallback(
    (prompt: "edit-url" | "open-url" | "new-url" | "rename-koma" | "rename-sheet") => {
      const ctx = getPromptContext();
      if (
        (prompt === "edit-url" || prompt === "open-url" || prompt === "new-url") &&
        ctx.focusedKomaKind !== "web"
      ) {
        showToast("Focus a Web Koma to edit its URL");
        return;
      }
      if (prompt === "rename-koma" && !ctx.focusedKomaId) {
        showToast("No focused Koma to rename");
        return;
      }
      openOverlaySeqRef.current += 1;
      openOverlayState(routerRef.current, "palette");
      const initialValue =
        prompt === "edit-url" || prompt === "new-url"
          ? (ctx.focusedWebUrl ?? "")
          : prompt === "open-url"
            ? ""
            : prompt === "rename-koma"
              ? (ctx.focusedKomaLabel ?? "")
              : (ctx.activeSheetLabel ?? "");
      setPromptRequest({ mode: prompt, initialValue, seq: ++promptSeqRef.current });
      setActiveOverlay("palette");
    },
    [getPromptContext, showToast],
  );

  const handleOverlayClosed = useCallback(
    (reason: "escape" | "execute") => {
      openOverlaySeqRef.current += 1;
      const snap = snapshotRef.current;
      const executeMode: InputModeKind =
        snap?.mode === "overview" || snap?.mode === "koma-mode" ? snap.mode : "content-input";
      const nextMode = closeOverlayState(routerRef.current, reason, executeMode);
      setPromptRequest(null);
      setActiveOverlay("none");
      setMode(nextMode);
      if (reason === "escape" && nextMode !== "width-mode") {
        void dispatch({ op: "set-input-mode", mode: nextMode });
      }
    },
    [dispatch],
  );

  const openOverlay = useCallback(
    async (target: Exclude<OverlayKind, "none">) => {
      const seq = ++openOverlaySeqRef.current;
      if (routerRef.current.activeOverlay === target) {
        const restored = closeOverlayState(routerRef.current, "escape");
        setPromptRequest(null);
        setActiveOverlay("none");
        setMode(restored);
        if (restored !== "width-mode") {
          void dispatch({ op: "set-input-mode", mode: restored });
        }
        return;
      }
      openOverlayState(routerRef.current, target);
      setPromptRequest(null);
      if (target === "drawer" || target === "notifications" || target === "status") {
        try {
          const latest = await window.komaDesktop.getWorkspace();
          if (seq !== openOverlaySeqRef.current) return;
          applySnapshot(latest);
        } catch (err: unknown) {
          if (seq !== openOverlaySeqRef.current) return;
          showToast(err instanceof Error ? err.message : String(err));
        }
      }
      if (seq !== openOverlaySeqRef.current) return;
      setActiveOverlay(target);
    },
    [applySnapshot, dispatch, showToast],
  );

  // Mount Overview pure-TS animation engine and bootstrap workspace connection.
  useEffect(() => {
    document.documentElement.classList.add("controller");
    window.komaDesktop.onOverviewScroll((x) => {
      overviewXRef.current = x;
    });

    if (overviewElRef.current && viewportRef.current) {
      overviewRef.current = createOverviewController({
        container: overviewElRef.current,
        scrollLeft: () => overviewXRef.current,
        viewport: viewportRef.current,
        dispatch,
        bridge: window.komaDesktop,
        onSyncVisuals: (_, visible) => {
          setOverviewVisible(visible);
        },
      });
    }

    const onCompStart = () => {
      routerRef.current.composing = true;
    };
    const onCompEnd = () => {
      routerRef.current.composing = false;
    };
    window.addEventListener("compositionstart", onCompStart);
    window.addEventListener("compositionend", onCompEnd);
    window.addEventListener("focusout", onCompEnd);
    window.addEventListener("blur", onCompEnd);

    const offShortcut = window.komaDesktop.onWorkspaceShortcut((action) => {
      const router = routerRef.current;
      if (router.composing || dialogOpenRef.current) return;
      switch (action) {
        case "edit-focused-url":
          openPalettePrompt("edit-url");
          return;
        case "open-focused-url":
          openPalettePrompt("open-url");
          return;
        case "open-url-in-new-koma":
          openPalettePrompt("new-url");
          return;
        case "rename-focused-koma":
          openPalettePrompt("rename-koma");
          return;
        case "rename-current-sheet":
          openPalettePrompt("rename-sheet");
          return;
        case "width-mode":
          router.mode = "width-mode";
          setMode("width-mode");
          showToast("Width Mode: 1-9 preset, +/- resize, f max, c center, Esc exit");
          return;
        case "center-focused-koma":
          window.komaDesktop.centerFocused();
          return;
        case "overview-zoom-in":
          if (overviewRef.current?.isInOverview()) overviewRef.current.adjustZoom(1);
          return;
        case "overview-zoom-out":
          if (overviewRef.current?.isInOverview()) overviewRef.current.adjustZoom(-1);
          return;
        case "overview-zoom-reset":
          if (overviewRef.current?.isInOverview()) overviewRef.current.resetZoom();
          return;
        case "palette":
        case "sheet-overlay":
        case "drawer":
        case "notifications":
        case "status":
        case "shortcuts":
          if (router.activeOverlay !== "none" && router.activeOverlay !== action) return;
          if (router.mode === "overview" && action === "sheet-overlay") return;
          void openOverlay(action);
          return;
        case "toggle-input-mode":
          if (router.activeOverlay !== "none" || router.mode === "overview") return;
          void dispatch({ op: action });
          return;
        case "toggle-overview":
        case "request-close-current-sheet":
        case "screenshot-focused-koma":
        case "copy-focused-koma-screenshot":
          if (router.activeOverlay !== "none") return;
          void dispatch({ op: action });
          return;
      }
    });

    const offWebPrompt = window.komaDesktop.onWebPrompt(setWebPrompt);
    const offAuth = window.komaDesktop.onAuthPrompt((prompt) => {
      if (!prompt) return;
      setAuthQueue((q) => (q.some((p) => p.requestId === prompt.requestId) ? q : [...q, prompt]));
    });
    const offMedia = window.komaDesktop.onDisplayMediaPrompt((prompt) => {
      if (!prompt) return;
      setDisplayMediaQueue((q) =>
        q.some((p) => p.requestId === prompt.requestId) ? q : [...q, prompt],
      );
    });
    const offAuthCancelled = window.komaDesktop.onAuthPromptCancelled((id) => {
      setAuthQueue((q) => q.filter((p) => p.requestId !== id));
    });
    const offMediaCancelled = window.komaDesktop.onDisplayMediaPromptCancelled((id) => {
      setDisplayMediaQueue((q) => q.filter((p) => p.requestId !== id));
    });

    const offChanged = window.komaDesktop.onWorkspaceChanged(() => {
      void window.komaDesktop
        .getWorkspace()
        .then((updated) => applySnapshot(updated))
        .catch((err: unknown) => showToast(err instanceof Error ? err.message : String(err)));
    });

    void (async () => {
      try {
        await window.komaDesktop.getInfo();
        await window.komaDesktop.ping("ready");
        const initial = await window.komaDesktop.getWorkspace();
        applySnapshot(initial);
        document.body.dataset.ready = "true";
      } catch (err: unknown) {
        showToast(`Error: ${err instanceof Error ? err.message : String(err)}`);
        document.body.dataset.ready = "error";
      }
    })();

    return () => {
      window.removeEventListener("compositionstart", onCompStart);
      window.removeEventListener("compositionend", onCompEnd);
      window.removeEventListener("focusout", onCompEnd);
      window.removeEventListener("blur", onCompEnd);
      offShortcut();
      offWebPrompt();
      offAuth();
      offMedia();
      offAuthCancelled();
      offMediaCancelled();
      offChanged();
      overviewRef.current?.destroy();
      overviewRef.current = null;
    };
  }, [applySnapshot, dispatch, openOverlay, openPalettePrompt, showToast]);

  // Global mode key router runs only while no overlay owns keyboard input.
  useLayoutEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (dialogOpen || activeOverlay !== "none") return;
      const action = routeKeyInput(routerRef.current, e, snapshotRef.current?.config);
      switch (action.kind) {
        case "ignore-ime":
        case "forward-to-content":
        case "overlay-handled":
          return;
        case "open-prompt":
          e.preventDefault();
          openPalettePrompt(action.prompt);
          return;
        case "enter-width-mode":
          e.preventDefault();
          routerRef.current.mode = "width-mode";
          setMode("width-mode");
          showToast("Width Mode: 1-9 preset, +/- resize, f max, c center, Esc exit");
          return;
        case "center-focused-koma":
          e.preventDefault();
          window.komaDesktop.centerFocused();
          return;
        case "overview-zoom":
          if (overviewRef.current?.isInOverview()) {
            e.preventDefault();
            if (action.delta === 0) overviewRef.current.resetZoom();
            else overviewRef.current.adjustZoom(action.delta);
          }
          return;
        case "resize-koma":
          e.preventDefault();
          void dispatch({
            op: "resize-focused-koma",
            step: action.direction,
            usableWidth: viewportRef.current?.clientWidth ?? 1200,
          });
          return;
        case "toggle-overlay":
          e.preventDefault();
          void openOverlay(action.overlay);
          return;
        case "close-overlay":
          e.preventDefault();
          handleOverlayClosed("escape");
          return;
        case "command":
          e.preventDefault();
          if (action.command.op === "set-input-mode" && routerRef.current.mode === "width-mode") {
            routerRef.current.mode = action.command.mode;
            setMode(action.command.mode);
          }
          void dispatch(action.command);
          return;
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    activeOverlay,
    dialogOpen,
    dispatch,
    handleOverlayClosed,
    openOverlay,
    openPalettePrompt,
    showToast,
  ]);

  const handleToastSize = useCallback((width: number, height: number) => {
    setToastSize((prev) =>
      prev.width === width && prev.height === height ? prev : { width, height },
    );
  }, []);

  const handleConfirmCloseSheet = useCallback(
    (sheetId: SheetId) => {
      setPendingConfirm(null);
      void dispatch({ op: "close-sheet", sheetId, force: true });
    },
    [dispatch],
  );

  const handleCancelConfirm = useCallback(() => {
    setPendingConfirm(null);
  }, []);

  const handleCloseShortcuts = useCallback(() => {
    handleOverlayClosed("escape");
  }, [handleOverlayClosed]);

  const handleAuthSubmit = useCallback((requestId: number, username: string, password: string) => {
    setAuthQueue((q) => q.filter((p) => p.requestId !== requestId));
    void window.komaDesktop.resolveAuthPrompt(requestId, { username, password }).catch(() => {});
  }, []);

  const handleAuthCancel = useCallback((requestId: number) => {
    setAuthQueue((q) => q.filter((p) => p.requestId !== requestId));
    void window.komaDesktop.resolveAuthPrompt(requestId, null).catch(() => {});
  }, []);

  const handleMediaSelect = useCallback((requestId: number, sourceId: string, audio: boolean) => {
    setDisplayMediaQueue((q) => q.filter((p) => p.requestId !== requestId));
    void window.komaDesktop
      .resolveDisplayMediaPrompt(requestId, { sourceId, audio })
      .catch(() => {});
  }, []);

  const handleMediaCancel = useCallback((requestId: number) => {
    setDisplayMediaQueue((q) => q.filter((p) => p.requestId !== requestId));
    void window.komaDesktop.resolveDisplayMediaPrompt(requestId, null).catch(() => {});
  }, []);

  return (
    <>
      <div
        id="workspace-background"
        inert={dialogOpen}
        onFocusIn={(e) => {
          if (e.target instanceof HTMLElement) workspaceFocus.current = e.target;
        }}
        onFocusOut={() => {
          if (!dialogOpenRef.current) workspaceFocus.current = null;
        }}
      >
        <div id="sheet-strip-viewport" ref={viewportRef} aria-label="Sheet strip" />
        <div id="overview-layer" ref={overviewElRef} aria-label="Overview" hidden />
        <SheetOverlay
          open={activeOverlay === "sheet-overlay"}
          snapshot={snapshot}
          dispatch={dispatch}
          onClose={handleOverlayClosed}
        />
        <Palette
          open={activeOverlay === "palette"}
          promptRequest={promptRequest}
          bridge={window.komaDesktop}
          dispatch={dispatch}
          onClose={handleOverlayClosed}
          onOpenOverlay={(target) => void openOverlay(target)}
          onCenterFocused={() => window.komaDesktop.centerFocused()}
          getPromptContext={getPromptContext}
          onToast={showToast}
        />
        <DrawerOverlay
          open={activeOverlay === "drawer"}
          snapshot={snapshot}
          dispatch={dispatch}
          onClose={handleOverlayClosed}
        />
        <NotificationsOverlay
          open={activeOverlay === "notifications"}
          snapshot={snapshot}
          dispatch={dispatch}
          onClose={handleOverlayClosed}
        />
        <StatusOverlay
          open={activeOverlay === "status"}
          snapshot={snapshot}
          dispatch={dispatch}
          onClose={handleOverlayClosed}
        />
        <ShortcutsHelpModal
          open={activeOverlay === "shortcuts"}
          lines={snapshot?.config.shortcutHelp ?? []}
          onClose={handleCloseShortcuts}
        />
        <Toaster
          onSizeChange={handleToastSize}
          onOpen={(notificationId) => {
            void dispatch({ op: "focus-notification-source", notificationId });
          }}
        />
      </div>
      {pendingConfirm && (
        <ConfirmCloseSheetDialog
          key={pendingConfirm.sheetId}
          active={frontDialog === pendingConfirm}
          confirm={pendingConfirm}
          onCancel={handleCancelConfirm}
          onConfirm={handleConfirmCloseSheet}
        />
      )}
      {authPrompt && (
        <AuthPromptModal
          key={authPrompt.requestId}
          active={frontDialog === authPrompt}
          prompt={authPrompt}
          onSubmit={handleAuthSubmit}
          onCancel={handleAuthCancel}
        />
      )}
      {displayMediaPrompt && (
        <DisplayMediaPromptModal
          key={displayMediaPrompt.requestId}
          active={frontDialog === displayMediaPrompt}
          prompt={displayMediaPrompt}
          onSelect={handleMediaSelect}
          onCancel={handleMediaCancel}
        />
      )}
      {webPrompt && <WebPromptModal key={webPrompt.requestId} prompt={webPrompt} />}
    </>
  );
}

function mountOverlay(): void {
  const root = document.getElementById("workspace-root");
  if (!root) {
    document.body.dataset.ready = "error";
    return;
  }
  render(<OverlayApp />, root);
}

if (document.readyState === "loading") {
  window.addEventListener("DOMContentLoaded", mountOverlay, { once: true });
} else {
  mountOverlay();
}
