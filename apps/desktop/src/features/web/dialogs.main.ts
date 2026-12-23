import { ipcMain, shell, type BrowserWindow, type WebContents } from "electron";
import { basename } from "node:path";
import {
  DESKTOP_IPC_CHANNEL,
  isTrustedIpcSender,
  type DownloadUI,
  type WebPromptUI,
} from "../../platform/ipc.js";
import type { DownloadUpdateEvent } from "./web-permissions.main.js";

export function attachWebDialogs(win: BrowserWindow, ui: WebContents, uiUrl: string) {
  let nextId = 1;
  const prompts = new Map<number, { prompt: WebPromptUI; finish(value: string | null): void }>();
  const showNext = () => {
    if (!ui.isDestroyed())
      ui.send(`${DESKTOP_IPC_CHANNEL}:web-prompt`, prompts.values().next().value?.prompt ?? null);
  };

  function attachPrompt(wc: WebContents) {
    wc.ipc.on("koma:web-prompt", (event, message: unknown, initial: unknown) => {
      const frame = event.senderFrame;
      if (
        !frame ||
        frame !== wc.mainFrame ||
        ui.isDestroyed() ||
        typeof message !== "string" ||
        typeof initial !== "string" ||
        frame.url.startsWith("devtools:")
      ) {
        event.returnValue = null;
        return;
      }
      const requestId = nextId++;
      const prompt = { requestId, origin: frame.origin, message, initial };
      const abort = () => finish(null);
      function finish(value: string | null) {
        if (!prompts.delete(requestId)) return;
        wc.removeListener("destroyed", abort);
        event.returnValue = value;
        showNext();
      }
      // Only the calling page waits synchronously. The trusted overlay remains interactive.
      prompts.set(requestId, { prompt, finish });
      wc.once("destroyed", abort);
      if (prompts.size === 1) showNext();
    });
  }
  ipcMain.on(`${DESKTOP_IPC_CHANNEL}:web-prompt-response`, (event, id: unknown, value: unknown) => {
    if (!isTrustedIpcSender(event, ui, uiUrl) || typeof id !== "number") return;
    prompts.get(id)?.finish(typeof value === "string" ? value : null);
  });
  win.once("closed", () => {
    for (const request of prompts.values()) request.finish(null);
  });

  const downloads = new Map<number, { info: DownloadUI; action?: (() => void) | undefined }>();
  const publish = () => {
    if (!ui.isDestroyed())
      ui.send(
        `${DESKTOP_IPC_CHANNEL}:downloads`,
        Array.from(downloads.values(), (d) => d.info),
      );
  };
  function onDownloadUpdate(ev: DownloadUpdateEvent, cancel?: () => void) {
    const { id, state, receivedBytes, totalBytes, savePath } = ev;
    const info = {
      id,
      state,
      receivedBytes,
      totalBytes,
      filename: basename(savePath || ev.filename),
    };
    const action =
      state === "completed" && savePath ? () => shell.showItemInFolder(savePath) : cancel;
    downloads.set(id, { info, action });
    publish();
    if (state !== "progressing") {
      setTimeout(() => {
        downloads.delete(id);
        publish();
      }, 6000).unref();
    }
  }
  ipcMain.on(`${DESKTOP_IPC_CHANNEL}:download-action`, (event, id: unknown, action: unknown) => {
    if (!isTrustedIpcSender(event, ui, uiUrl) || typeof id !== "number") return;
    const entry = downloads.get(id);
    if (
      (action === "cancel" && entry?.info.state === "progressing") ||
      (action === "reveal" && entry?.info.state === "completed")
    )
      entry.action?.();
  });
  return { attachPrompt, onDownloadUpdate };
}
