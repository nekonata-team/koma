import { ipcMain, type IpcMainInvokeEvent, type BrowserWindow } from "electron";
import type { SheetStack } from "../sheet/sheet-stack.main.js";
import type { TerminalCellMetrics } from "../../platform/ipc.js";
import { computeTerminalGrid, computeWorkspaceContentBounds } from "../sheet/layout.shared.js";
import type { TerminalManager } from "./terminal-manager.main.js";
import { stripUiUrl } from "../../platform/paths.js";
import {
  DESKTOP_IPC_CHANNEL,
  isTrustedIpcSender,
  type TerminalFrame,
  type DesktopWorkspaceSnapshot,
  type KomaId,
  type SurfaceBounds,
} from "../../platform/contract.js";

export function attachTerminalStrip(
  win: BrowserWindow,
  stack: SheetStack,
  terminals: TerminalManager,
  workspaceIsActive: () => boolean,
  workspace: () => DesktopWorkspaceSnapshot,
  getDefaultBounds: () => SurfaceBounds,
) {
  const expectedStripUrl = stripUiUrl();
  const anyStripSender = (event: IpcMainInvokeEvent | Electron.IpcMainEvent) =>
    stack.layers.some((layer) =>
      isTrustedIpcSender(event, layer.strip.webContents, expectedStripUrl),
    );
  let terminalMetrics: TerminalCellMetrics | undefined;
  ipcMain.on(`${DESKTOP_IPC_CHANNEL}:terminal-metrics`, (event, raw: unknown) => {
    if (!anyStripSender(event)) return;
    if (!raw || typeof raw !== "object") return;
    const cellW = "cellW" in raw && typeof raw.cellW === "number" ? raw.cellW : NaN;
    const cellH = "cellH" in raw && typeof raw.cellH === "number" ? raw.cellH : NaN;
    const dpr = "dpr" in raw && typeof raw.dpr === "number" ? raw.dpr : NaN;
    if (
      !Number.isFinite(cellW) ||
      cellW <= 0 ||
      !Number.isFinite(cellH) ||
      cellH <= 0 ||
      !Number.isFinite(dpr) ||
      dpr <= 0
    ) {
      return;
    }
    if (
      terminalMetrics &&
      terminalMetrics.cellW === cellW &&
      terminalMetrics.cellH === cellH &&
      terminalMetrics.dpr === dpr
    ) {
      return;
    }
    terminalMetrics = { cellW, cellH, dpr };
    if (!workspaceIsActive()) return;
    const allContentBounds = computeWorkspaceContentBounds(workspace(), getDefaultBounds());
    for (const komaId of terminals.listKomaIds()) {
      const term = terminals.getSnapshot(komaId);
      if (!term || term.visible) continue;
      const layoutBounds = allContentBounds.get(komaId);
      if (layoutBounds) {
        terminals.syncLayoutBounds(komaId, layoutBounds, terminalMetrics);
      }
    }
  });
  let nextTerminalScreenshotRequestId = 1;
  const pendingTerminalScreenshots = new Map<
    number,
    (result: { png?: Buffer; error?: Error }) => void
  >();
  function renderTerminalFrameInStrip(frame: TerminalFrame): Promise<Buffer> {
    const stripWc = stack.active.strip.webContents;
    if (!workspaceIsActive() || stripWc.isDestroyed()) {
      return Promise.reject(new Error("Terminal renderer unavailable"));
    }
    const requestId = nextTerminalScreenshotRequestId++;
    return new Promise<Buffer>((resolve, reject) => {
      const failGone = () => finish({ error: new Error("Terminal renderer unavailable") });
      const timer = setTimeout(() => {
        finish({ error: new Error("Terminal screenshot timed out") });
      }, 10_000);
      function finish(result: { png?: Buffer; error?: Error }) {
        if (!pendingTerminalScreenshots.delete(requestId)) return;
        clearTimeout(timer);
        stripWc.removeListener("destroyed", failGone);
        stripWc.removeListener("render-process-gone", failGone);
        if (result.png) {
          resolve(result.png);
        } else {
          reject(result.error ?? new Error("Terminal screenshot unavailable"));
        }
      }
      pendingTerminalScreenshots.set(requestId, finish);
      stripWc.once("destroyed", failGone);
      stripWc.once("render-process-gone", failGone);
      stripWc.send(`${DESKTOP_IPC_CHANNEL}:terminal-screenshot-request`, requestId, frame);
    });
  }
  function dispose() {
    for (const finish of pendingTerminalScreenshots.values()) {
      finish({ error: new Error("Desktop window closed") });
    }
  }
  win.on("closed", dispose);
  ipcMain.on(
    `${DESKTOP_IPC_CHANNEL}:terminal-screenshot-response`,
    (event, requestId: unknown, result: unknown) => {
      if (!anyStripSender(event)) return;
      if (typeof requestId !== "number") return;
      const finish = pendingTerminalScreenshots.get(requestId);
      if (!finish) return;
      if (result && typeof result === "object") {
        if ("png" in result && result.png instanceof Uint8Array && result.png.byteLength > 0) {
          finish({ png: Buffer.from(result.png) });
          return;
        }
        if ("error" in result && typeof result.error === "string" && result.error.length > 0) {
          finish({ error: new Error(result.error) });
          return;
        }
      }
      finish({ error: new Error("Terminal screenshot unavailable") });
    },
  );

  return {
    dispose,
    getTerminalMetrics: () => terminalMetrics,
    getInitialTerminalGrid: (komaId: KomaId) => {
      if (!terminalMetrics) return undefined;
      try {
        const contentBounds = computeWorkspaceContentBounds(workspace(), getDefaultBounds()).get(
          komaId,
        );
        return contentBounds
          ? computeTerminalGrid(contentBounds.width, contentBounds.height, terminalMetrics)
          : undefined;
      } catch {
        return undefined;
      }
    },
    renderTerminalFrameInStrip,
    pollFrames() {
      for (const [id, { frame }] of terminals.pollAll(true)) {
        if (frame && !stack.overlay.webContents.isDestroyed()) {
          const layer = stack.layers.find((l) => l.contentBoundsByKomaId.has(id));
          layer?.strip.webContents.send(`${DESKTOP_IPC_CHANNEL}:terminal-frame`, id, frame);
        }
      }
    },
  };
}
