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

  function enqueue(
    promptBody: Omit<WebPromptUI, "requestId">,
    onFinish: (value: string | null) => void,
    wc?: WebContents,
  ) {
    const requestId = nextId++;
    const prompt: WebPromptUI = { requestId, ...promptBody };
    const abort = () => finish(null);
    function finish(value: string | null) {
      if (!prompts.delete(requestId)) return;
      wc?.removeListener("destroyed", abort);
      onFinish(value);
      showNext();
    }
    prompts.set(requestId, { prompt, finish });
    wc?.once("destroyed", abort);
    if (prompts.size === 1) showNext();
  }

  function requestDialog(promptBody: Omit<WebPromptUI, "requestId">): Promise<boolean> {
    if (ui.isDestroyed()) return Promise.resolve(false);
    return new Promise((resolve) => {
      enqueue(promptBody, (value) => resolve(value !== null));
    });
  }

  function attachPrompt(wc: WebContents) {
    const handleSync = (
      event: Electron.IpcMainEvent,
      kind: "alert" | "confirm" | "prompt",
      message: unknown,
      initial: unknown,
      fallback: string | boolean | null,
    ) => {
      const frame = event.senderFrame;
      if (
        !frame ||
        frame !== wc.mainFrame ||
        ui.isDestroyed() ||
        typeof message !== "string" ||
        (kind === "prompt" && typeof initial !== "string") ||
        frame.url.startsWith("devtools:")
      ) {
        event.returnValue = fallback;
        return;
      }
      // Only the calling page waits synchronously. The trusted overlay remains interactive.
      enqueue(
        {
          kind,
          origin: frame.origin,
          message,
          ...(kind === "prompt" && typeof initial === "string" ? { initial } : {}),
        },
        (value) => {
          event.returnValue = kind === "confirm" ? value !== null : kind === "alert" ? null : value;
        },
        wc,
      );
    };
    wc.ipc.on("koma:web-alert", (event, message: unknown) => {
      handleSync(event, "alert", message, "", null);
    });
    wc.ipc.on("koma:web-confirm", (event, message: unknown) => {
      handleSync(event, "confirm", message, "", false);
    });
    wc.ipc.on("koma:web-prompt", (event, message: unknown, initial: unknown) => {
      handleSync(event, "prompt", message, initial, null);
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
  return { attachPrompt, requestDialog, onDownloadUpdate };
}
