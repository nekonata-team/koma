import { ipcMain, shell, type BrowserWindow, type WebContents } from "electron";
import { basename } from "node:path";
import { DESKTOP_IPC_CHANNEL, isTrustedIpcSender, type ToastUI } from "../../platform/ipc.js";
import type { DownloadUpdateEvent } from "../web/web-permissions.main.js";
import { LONG_TOAST_DURATION_MS, SHORT_TOAST_DURATION_MS } from "./toast-timing.shared.js";

const MAX_VISIBLE = 3;

interface ToastEntry {
  toast: ToastUI;
  duration: number | null;
  timer?: ReturnType<typeof setTimeout>;
  downloadAction?: (() => void) | undefined;
}

export function attachToastStack(win: BrowserWindow, ui: WebContents, uiUrl: string) {
  const entries = new Map<string, ToastEntry>();
  let subscribed = false;
  let closed = false;

  function publish() {
    if (!subscribed || ui.isDestroyed()) return;
    const visible = Array.from(entries.values()).slice(0, MAX_VISIBLE);
    for (const entry of visible) {
      if (entry.duration !== null && entry.timer === undefined) {
        entry.timer = setTimeout(() => dismiss(entry.toast.id), entry.duration);
      }
    }
    ui.send(`${DESKTOP_IPC_CHANNEL}:toast-stack`, {
      visible: visible.map(({ toast }) => toast),
      waiting: entries.size - visible.length,
    });
  }

  function dismiss(id: string) {
    const entry = entries.get(id);
    if (!entry) return;
    clearTimeout(entry.timer);
    entries.delete(id);
    publish();
  }

  function upsert(entry: ToastEntry) {
    if (closed) return;
    clearTimeout(entries.get(entry.toast.id)?.timer);
    entries.set(entry.toast.id, entry);
    publish();
  }

  function showToast(message: string, notificationId?: string) {
    upsert(
      notificationId === undefined
        ? { toast: { kind: "result", id: "result", message }, duration: SHORT_TOAST_DURATION_MS }
        : {
            toast: {
              kind: "notification",
              id: `notification:${notificationId}`,
              message,
              notificationId,
            },
            duration: LONG_TOAST_DURATION_MS,
          },
    );
  }

  function onDownloadUpdate(ev: DownloadUpdateEvent, cancel?: () => void) {
    const { id, state, receivedBytes, totalBytes, savePath } = ev;
    upsert({
      toast: {
        kind: "download",
        id: `download:${id}`,
        filename: basename(savePath || ev.filename),
        state,
        receivedBytes,
        totalBytes,
      },
      duration: state === "progressing" ? null : SHORT_TOAST_DURATION_MS,
      downloadAction:
        state === "completed" && savePath ? () => shell.showItemInFolder(savePath) : cancel,
    });
  }

  function subscribe(event: Electron.IpcMainEvent) {
    if (!isTrustedIpcSender(event, ui, uiUrl)) return;
    subscribed = true;
    publish();
  }
  function requestToast(event: Electron.IpcMainEvent, message: unknown) {
    if (isTrustedIpcSender(event, ui, uiUrl) && typeof message === "string") showToast(message);
  }
  function performAction(event: Electron.IpcMainEvent, id: unknown, action: unknown) {
    if (!isTrustedIpcSender(event, ui, uiUrl) || typeof id !== "string") return;
    const entry = entries.get(id);
    if (!entry) return;
    const toast = entry.toast;
    if (action === "dismiss" && (toast.kind !== "download" || toast.state !== "progressing")) {
      dismiss(id);
    } else if (
      toast.kind === "download" &&
      ((action === "cancel" && toast.state === "progressing") ||
        (action === "reveal" && toast.state === "completed"))
    ) {
      entry.downloadAction?.();
    }
  }

  ipcMain.on(`${DESKTOP_IPC_CHANNEL}:subscribe-toast-stack`, subscribe);
  ipcMain.on(`${DESKTOP_IPC_CHANNEL}:show-toast`, requestToast);
  ipcMain.on(`${DESKTOP_IPC_CHANNEL}:toast-action`, performAction);
  win.once("closed", () => {
    closed = true;
    for (const entry of entries.values()) clearTimeout(entry.timer);
    entries.clear();
    ipcMain.off(`${DESKTOP_IPC_CHANNEL}:subscribe-toast-stack`, subscribe);
    ipcMain.off(`${DESKTOP_IPC_CHANNEL}:show-toast`, requestToast);
    ipcMain.off(`${DESKTOP_IPC_CHANNEL}:toast-action`, performAction);
  });

  return { showToast, onDownloadUpdate };
}
