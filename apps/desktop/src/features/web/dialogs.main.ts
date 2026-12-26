import { ipcMain, type BrowserWindow, type WebContents } from "electron";
import { DESKTOP_IPC_CHANNEL, isTrustedIpcSender, type WebPromptUI } from "../../platform/ipc.js";

export function attachWebDialogs(win: BrowserWindow, ui: WebContents, uiUrl: string) {
  let nextId = 1;
  let disposed = false;
  const prompts = new Map<
    number,
    { prompt: WebPromptUI; finish(value: string | null | undefined): void }
  >();
  const showNext = () => {
    if (!disposed && !ui.isDestroyed())
      ui.send(`${DESKTOP_IPC_CHANNEL}:web-prompt`, prompts.values().next().value?.prompt ?? null);
  };

  function enqueue(
    promptBody: Omit<WebPromptUI, "requestId">,
    onFinish: (value: string | null | undefined) => void,
    sources: readonly WebContents[],
  ) {
    if (disposed || ui.isDestroyed() || sources.some((source) => source.isDestroyed())) {
      onFinish(undefined);
      return;
    }
    const requestId = nextId++;
    const prompt: WebPromptUI = { requestId, ...promptBody };
    const abort = () => finish(undefined);
    function finish(value: string | null | undefined) {
      const isActive = prompts.keys().next().value === requestId;
      if (!prompts.delete(requestId)) return;
      for (const source of sources) source.removeListener("destroyed", abort);
      onFinish(value);
      if (isActive) showNext();
    }
    prompts.set(requestId, { prompt, finish });
    for (const source of sources) source.once("destroyed", abort);
    if (prompts.size === 1) showNext();
  }

  function requestDialog(
    promptBody: Omit<WebPromptUI, "requestId">,
    sources: readonly WebContents[],
  ): Promise<boolean | null> {
    return new Promise((resolve) => {
      enqueue(promptBody, (value) => resolve(value === undefined ? null : value !== null), sources);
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
          if (!wc.isDestroyed()) {
            event.returnValue =
              kind === "confirm"
                ? typeof value === "string"
                : kind === "alert"
                  ? null
                  : (value ?? null);
          }
        },
        [wc],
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
  const responseChannel = `${DESKTOP_IPC_CHANNEL}:web-prompt-response`;
  const onResponse = (event: Electron.IpcMainEvent, id: unknown, value: unknown) => {
    if (!isTrustedIpcSender(event, ui, uiUrl) || id !== prompts.keys().next().value) return;
    if (typeof id === "number") prompts.get(id)?.finish(typeof value === "string" ? value : null);
  };
  function dispose() {
    if (disposed) return;
    disposed = true;
    ipcMain.off(responseChannel, onResponse);
    for (const request of prompts.values()) request.finish(undefined);
  }
  ipcMain.on(responseChannel, onResponse);
  win.once("closed", dispose);

  return { attachPrompt, requestDialog, dispose };
}
