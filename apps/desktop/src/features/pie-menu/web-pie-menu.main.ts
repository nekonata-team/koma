import {
  PIE_MENU_IPC_CHANNEL,
  WEB_CONTENT_PREFERENCES,
  isTrustedIpcSender,
  type KomaId,
  type PieMenuCancelReason,
  type PieMenuNode,
  type PieMenuOpenPayload,
} from "../../platform/contract.js";
import type { ViewBounds } from "../workspace/lifecycle.main.js";
import {
  canFollowPageLink,
  type WebContentsLike,
  type WebContextMenuEvent,
  type WebContextMenuParamsLike,
  type WebKomaManager,
} from "../web/web-koma-manager.main.js";

export interface WebPieMenuBuildInput {
  params: WebContextMenuParamsLike;
  canGoBack: boolean;
  canGoForward: boolean;
}

export interface PieMenuOverlayHost {
  show(payload: PieMenuOpenPayload, bounds: ViewBounds): void;
  hide(): void;
  dispose(): void;
}

export interface WebPieMenuActions {
  webManager: Pick<WebKomaManager, "goBack" | "goForward" | "reload" | "openDevTools" | "getState">;
  writeClipboard(text: string): void;
  focusKoma(komaId: KomaId): void;
  closeKoma(komaId: KomaId): void;
  openWebKoma(url: string, label?: string): void;
  openExternalUrl?(url: string): void;
  inspectInKoma?(komaId: KomaId, x: number, y: number): void;
  getWindowBounds(): ViewBounds;
}

interface ActivePieMenuSession {
  requestId: number;
  komaId: KomaId;
  webContents: WebContentsLike;
  params: WebContextMenuParamsLike;
}

export function buildWebPieMenuNodes(input: WebPieMenuBuildInput): PieMenuNode[] {
  const { params, canGoBack, canGoForward } = input;
  const primary: PieMenuNode[] = [];
  const linkNodes: PieMenuNode[] = [];
  const imageNodes: PieMenuNode[] = [];
  const moreNodes: PieMenuNode[] = [];

  if (canGoBack) {
    primary.push({ key: "cmd:back", label: "Back", enabled: true });
  }
  if (canGoForward) {
    primary.push({ key: "cmd:forward", label: "Forward", enabled: true });
  }
  primary.push({ key: "cmd:reload", label: "Reload", enabled: true });

  if (params.isEditable && params.editFlags.canCut) {
    primary.push({ key: "cmd:cut", label: "Cut", enabled: true });
  }
  if (params.editFlags.canCopy && (params.selectionText.trim().length > 0 || params.isEditable)) {
    primary.push({ key: "cmd:copy", label: "Copy", enabled: true });
  }
  if (params.isEditable && params.editFlags.canPaste) {
    primary.push({ key: "cmd:paste", label: "Paste", enabled: true });
  }

  if (params.linkURL.trim().length > 0) {
    linkNodes.push(
      { key: "link:new_koma", label: "New Koma", enabled: true },
      { key: "link:copy_url", label: "Copy URL", enabled: true },
    );
  }

  if (params.mediaType === "image" && params.srcURL.trim().length > 0) {
    imageNodes.push(
      { key: "image:new_koma", label: "New Koma", enabled: true },
      { key: "image:save_as", label: "Save As...", enabled: true },
      { key: "image:copy_url", label: "Copy URL", enabled: true },
    );
  }

  if (params.isEditable && params.editFlags.canUndo) {
    moreNodes.push({ key: "cmd:undo", label: "Undo", enabled: true });
  }
  if (params.isEditable && params.editFlags.canRedo) {
    moreNodes.push({ key: "cmd:redo", label: "Redo", enabled: true });
  }
  if (
    params.editFlags.canSelectAll &&
    (params.isEditable || params.selectionText.trim().length > 0)
  ) {
    moreNodes.push({ key: "cmd:select_all", label: "Select All", enabled: true });
  }
  const sourceTarget = (params.frameURL || params.pageURL).trim();
  if (sourceTarget.length > 0 && !sourceTarget.startsWith("view-source:")) {
    moreNodes.push({ key: "cmd:source", label: "Source", enabled: true });
  }
  moreNodes.push({ key: "cmd:inspect", label: "Inspect", enabled: true });

  if (linkNodes.length > 0) {
    primary.push({
      key: "group:link",
      label: "Link",
      enabled: true,
      children: linkNodes,
    });
  }
  if (imageNodes.length > 0) {
    primary.push({
      key: "group:image",
      label: "Image",
      enabled: true,
      children: imageNodes,
    });
  }
  if (moreNodes.length === 1 && moreNodes[0] && primary.length < 7) {
    primary.push(moreNodes[0]);
  } else if (moreNodes.length > 0) {
    primary.push({
      key: "group:more",
      label: "More",
      enabled: true,
      children: moreNodes,
    });
  }

  primary.push({
    key: "group:koma",
    label: "Koma",
    enabled: true,
    children: [
      { key: "koma:close", label: "Close", enabled: true },
      { key: "koma:duplicate", label: "Duplicate", enabled: true },
      { key: "koma:copy_url", label: "Copy URL", enabled: true },
    ],
  });

  return primary;
}

function leafKeyFromPath(keyPath: string): string {
  const idx = keyPath.lastIndexOf("/");
  return idx >= 0 ? keyPath.slice(idx + 1) : keyPath;
}

export class WebPieMenuController {
  private readonly overlay: PieMenuOverlayHost;
  private readonly actions: WebPieMenuActions;
  private nextRequestId = 1;
  private active: ActivePieMenuSession | null = null;

  constructor(overlay: PieMenuOverlayHost, actions: WebPieMenuActions) {
    this.overlay = overlay;
    this.actions = actions;
  }

  isOpen(): boolean {
    return this.active !== null;
  }

  activeKomaId(): KomaId | null {
    return this.active?.komaId ?? null;
  }

  handleContextMenu(event: WebContextMenuEvent, offset = { x: 0, y: 0 }): number {
    if (this.active) {
      this.cancel(this.active.requestId, "blur");
    }

    const requestId = this.nextRequestId++;
    const { komaId, view, webContents, params } = event;
    this.actions.focusKoma(komaId);

    const viewBounds = view.getBounds?.() ?? { x: 0, y: 0, width: 0, height: 0 };
    const winBounds = this.actions.getWindowBounds();
    const nodes = buildWebPieMenuNodes({
      params,
      canGoBack: webContents.navigationHistory.canGoBack(),
      canGoForward: webContents.navigationHistory.canGoForward(),
    });

    this.active = {
      requestId,
      komaId,
      webContents,
      params,
    };

    this.overlay.show(
      {
        requestId,
        komaId,
        anchorX: offset.x + viewBounds.x + params.x,
        anchorY: offset.y + viewBounds.y + params.y,
        viewportWidth: winBounds.width,
        viewportHeight: winBounds.height,
        nodes,
      },
      { x: 0, y: 0, width: winBounds.width, height: winBounds.height },
    );

    return requestId;
  }

  pick(requestId: number, keyPath: string): boolean {
    const session = this.active;
    if (!session || session.requestId !== requestId) {
      return false;
    }
    this.active = null;
    this.overlay.hide();

    const leaf = leafKeyFromPath(keyPath);
    const { komaId, webContents, params } = session;
    const state = this.actions.webManager.getState(komaId);

    if (leaf !== "koma:close") {
      webContents.focus?.();
    }

    switch (leaf) {
      case "cmd:back":
        this.actions.webManager.goBack(komaId);
        return true;
      case "cmd:forward":
        this.actions.webManager.goForward(komaId);
        return true;
      case "cmd:reload":
        this.actions.webManager.reload(komaId);
        return true;
      case "cmd:cut":
        webContents.cut?.();
        return true;
      case "cmd:copy":
        webContents.copy?.();
        return true;
      case "cmd:paste":
        webContents.paste?.();
        return true;
      case "cmd:undo":
        webContents.undo?.();
        return true;
      case "cmd:redo":
        webContents.redo?.();
        return true;
      case "cmd:select_all":
        webContents.selectAll?.();
        return true;
      case "cmd:source": {
        const target = (params.frameURL || params.pageURL || state?.url || "").trim();
        if (
          target.length > 0 &&
          !target.startsWith("view-source:") &&
          canFollowPageLink(target, webContents.getURL())
        ) {
          this.actions.openWebKoma(`view-source:${target}`, `Source: ${target}`);
        }
        return true;
      }
      case "cmd:inspect":
        if (this.actions.inspectInKoma) {
          this.actions.inspectInKoma(komaId, Math.round(params.x), Math.round(params.y));
        } else {
          webContents.inspectElement?.(Math.round(params.x), Math.round(params.y));
          this.actions.webManager.openDevTools(komaId);
        }
        return true;
      case "link:new_koma": {
        const url = params.linkURL.trim();
        if (url.length > 0) {
          if (canFollowPageLink(url, webContents.getURL())) {
            this.actions.openWebKoma(url);
          } else {
            const lower = url.toLowerCase();
            if (lower.startsWith("mailto:") || lower.startsWith("tel:")) {
              this.actions.openExternalUrl?.(url);
            }
          }
        }
        return true;
      }
      case "link:copy_url":
        if (params.linkURL.trim().length > 0) {
          this.actions.writeClipboard(params.linkURL);
        }
        return true;
      case "image:new_koma": {
        const url = params.srcURL.trim();
        if (url.length > 0 && canFollowPageLink(url, webContents.getURL())) {
          this.actions.openWebKoma(url);
        }
        return true;
      }
      case "image:save_as":
        if (params.srcURL.trim().length > 0) {
          webContents.downloadURL?.(params.srcURL);
        }
        return true;
      case "image:copy_url":
        if (params.srcURL.trim().length > 0) {
          this.actions.writeClipboard(params.srcURL);
        }
        return true;
      case "koma:close":
        this.actions.closeKoma(komaId);
        return true;
      case "koma:duplicate": {
        const targetUrl = (state?.url || params.pageURL || "about:blank").trim();
        this.actions.openWebKoma(targetUrl, state?.title || targetUrl);
        return true;
      }
      case "koma:copy_url": {
        const targetUrl = (state?.url || params.pageURL || "").trim();
        if (targetUrl.length > 0) {
          this.actions.writeClipboard(targetUrl);
        }
        return true;
      }
      default:
        return false;
    }
  }

  cancel(requestId?: number, reason: PieMenuCancelReason = "escape"): boolean {
    const session = this.active;
    if (!session) {
      return false;
    }
    if (requestId !== undefined && session.requestId !== requestId) {
      return false;
    }
    this.active = null;
    this.overlay.hide();
    if (reason !== "blur") {
      session.webContents.focus?.();
    }
    return true;
  }

  dispose(): void {
    this.active = null;
    this.overlay.dispose();
  }
}

export async function createElectronPieMenuOverlay(options: {
  win: Electron.BrowserWindow;
  ipcMain: Electron.IpcMain;
  WebContentsViewCtor: typeof Electron.WebContentsView;
  preloadPath: string;
  htmlPath: string;
  htmlUrl: string;
  onPick: (requestId: number, keyPath: string) => void;
  onCancel: (requestId: number, reason: PieMenuCancelReason) => void;
}): Promise<PieMenuOverlayHost> {
  const { win, ipcMain, WebContentsViewCtor, preloadPath, htmlPath, htmlUrl, onPick, onCancel } =
    options;

  const overlayView = new WebContentsViewCtor({
    webPreferences: {
      ...WEB_CONTENT_PREFERENCES,
      preload: preloadPath,
    },
  });
  overlayView.setBackgroundColor("#00000000");
  overlayView.setVisible(false);
  overlayView.webContents.on("will-navigate", (event) => {
    event.preventDefault();
  });
  overlayView.webContents.setWindowOpenHandler(() => ({ action: "deny" }));

  let attached = false;
  let disposed = false;

  const attach = (bounds: ViewBounds) => {
    if (disposed) {
      return;
    }
    overlayView.setBounds(bounds);
    if (!attached) {
      win.contentView.addChildView(overlayView);
      attached = true;
    }
    overlayView.setVisible(true);
    overlayView.webContents.focus();
  };

  const detach = () => {
    if (disposed) {
      return;
    }
    overlayView.setVisible(false);
    if (attached) {
      win.contentView.removeChildView(overlayView);
      attached = false;
    }
  };

  ipcMain.handle(
    PIE_MENU_IPC_CHANNEL,
    (event: Electron.IpcMainInvokeEvent, op: unknown, ...args: unknown[]) => {
      if (!isTrustedIpcSender(event, overlayView.webContents, htmlUrl)) {
        throw new Error("Rejected PieMenu IPC call from untrusted sender");
      }
      if (op === "pick") {
        const [requestId, keyPath] = args;
        if (typeof requestId === "number" && typeof keyPath === "string") {
          onPick(requestId, keyPath);
        }
        return;
      }
      if (op === "cancel") {
        const [requestId, reason] = args;
        if (
          typeof requestId === "number" &&
          (reason === "escape" || reason === "outside" || reason === "hub" || reason === "blur")
        ) {
          onCancel(requestId, reason);
        }
      }
    },
  );

  await overlayView.webContents.loadFile(htmlPath);

  return {
    show(payload, bounds) {
      attach(bounds);
      overlayView.webContents.send(`${PIE_MENU_IPC_CHANNEL}:open`, payload);
    },
    hide() {
      if (!disposed) {
        overlayView.webContents.send(`${PIE_MENU_IPC_CHANNEL}:close`);
        detach();
      }
    },
    dispose() {
      if (disposed) {
        return;
      }
      detach();
      disposed = true;
      ipcMain.removeHandler(PIE_MENU_IPC_CHANNEL);
      overlayView.webContents.close();
    },
  };
}
