import type { KomaId, PieMenuCancelReason, PieMenuNode } from "../../platform/contract.js";
import type { PieMenuOverlayHost } from "./web-pie-menu.main.js";
import type { TerminalContextMenuEvent } from "../terminal/terminal-manager.main.js";
import type { ViewBounds } from "../workspace/lifecycle.main.js";

export interface TerminalPieMenuActions {
  writeClipboard(text: string): void;
  readClipboard(): string | Promise<string>;
  pasteTerminal(komaId: KomaId, text: string): void;
  clearTerminal(komaId: KomaId): void;
  openExternalUrl(url: string): void;
  searchSelection(komaId: KomaId, text: string): void;
  focusKoma(komaId: KomaId): void;
  focusTerminalSurface(): void;
  closeKoma(komaId: KomaId): void;
  duplicateKoma(komaId: KomaId): void;
  getWindowBounds(): ViewBounds;
}

interface ActiveTerminalPieMenuSession {
  requestId: number;
  event: TerminalContextMenuEvent;
}

export function buildTerminalPieMenuNodes(input: {
  hasSelection: boolean;
  hasLink: boolean;
}): PieMenuNode[] {
  const nodes: PieMenuNode[] = [];
  if (input.hasLink) {
    nodes.push(
      { key: "term:open_link", label: "Open Link", enabled: true },
      { key: "term:copy_link", label: "Copy Link", enabled: true },
    );
  }
  if (input.hasSelection) {
    nodes.push(
      { key: "term:copy", label: "Copy", enabled: true },
      { key: "term:search", label: "Search", enabled: true },
    );
  }
  nodes.push(
    { key: "term:paste", label: "Paste", enabled: true },
    { key: "term:clear", label: "Clear", enabled: true },
    {
      key: "group:koma",
      label: "Koma",
      enabled: true,
      children: [
        { key: "koma:close", label: "Close", enabled: true },
        { key: "koma:duplicate", label: "Duplicate", enabled: true },
      ],
    },
  );
  return nodes;
}

function leafKeyFromPath(keyPath: string): string {
  const idx = keyPath.lastIndexOf("/");
  return idx >= 0 ? keyPath.slice(idx + 1) : keyPath;
}

export class TerminalPieMenuController {
  private readonly overlay: PieMenuOverlayHost;
  private readonly actions: TerminalPieMenuActions;
  private nextRequestId = 10000;
  private active: ActiveTerminalPieMenuSession | null = null;

  constructor(overlay: PieMenuOverlayHost, actions: TerminalPieMenuActions) {
    this.overlay = overlay;
    this.actions = actions;
  }

  isOpen(): boolean {
    return this.active !== null;
  }

  handleContextMenu(event: TerminalContextMenuEvent, offset = { x: 0, y: 0 }): number {
    if (this.active) {
      this.cancel(this.active.requestId, "blur");
    }

    const requestId = this.nextRequestId++;
    this.actions.focusKoma(event.komaId);

    const winBounds = this.actions.getWindowBounds();
    const hasSelection = (event.selectedText?.trim().length ?? 0) > 0;
    const nodes = buildTerminalPieMenuNodes({
      hasSelection,
      hasLink: Boolean(event.linkUrl),
    });

    this.active = { requestId, event };
    this.overlay.show(
      {
        requestId,
        komaId: event.komaId,
        anchorX: offset.x + event.clientX,
        anchorY: offset.y + event.clientY,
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
    const { komaId, selectedText, linkUrl } = session.event;

    if (leaf !== "koma:close" && leaf !== "term:search" && leaf !== "koma:duplicate") {
      this.actions.focusTerminalSurface();
    }

    switch (leaf) {
      case "term:copy":
        if (selectedText && selectedText.length > 0) {
          this.actions.writeClipboard(selectedText);
        }
        return true;
      case "term:paste": {
        void Promise.resolve(this.actions.readClipboard())
          .then((text) => {
            return text.length > 0 ? this.actions.pasteTerminal(komaId, text) : undefined;
          })
          .catch(() => {});
        return true;
      }
      case "term:open_link":
        if (linkUrl) {
          this.actions.openExternalUrl(linkUrl);
        }
        return true;
      case "term:copy_link":
        if (linkUrl) {
          this.actions.writeClipboard(linkUrl);
        }
        return true;
      case "term:search":
        if (selectedText && selectedText.trim().length > 0) {
          this.actions.searchSelection(komaId, selectedText);
        }
        return true;
      case "term:clear":
        this.actions.clearTerminal(komaId);
        return true;
      case "koma:close":
        this.actions.closeKoma(komaId);
        return true;
      case "koma:duplicate":
        this.actions.duplicateKoma(komaId);
        return true;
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
      this.actions.focusTerminalSurface();
    }
    return true;
  }

  dispose(): void {
    this.active = null;
  }
}
