import {
  desktopCapturer,
  ipcMain,
  type IpcMainInvokeEvent,
  type WebContents,
  type BrowserWindow,
} from "electron";
import type { WebKomaRegistryOptions } from "./web-koma-registry.main.js";
import { DESKTOP_IPC_CHANNEL, KomaId, isTrustedIpcSender } from "../../platform/contract.js";

export function attachSourcePrompts(
  win: BrowserWindow,
  ui: WebContents,
  expectedUiUrl: string,
  workspaceIsActive: () => boolean,
  getSource: (id: KomaId) => WebContents | undefined,
) {
  let nextPromptRequestId = 1;
  const pendingAuthPrompts = new Map<
    number,
    (creds: { username: string; password: string } | null) => void
  >();
  const pendingMediaPrompts = new Map<
    number,
    (sel: { sourceId: string; audio: boolean } | null) => void
  >();
  function requestSourcePrompt<T>(
    kind: "auth" | "display-media",
    pending: Map<number, (result: T | null) => void>,
    source: WebContents,
    prompt: object,
  ): Promise<T | null> {
    if (!workspaceIsActive() || source.isDestroyed()) return Promise.resolve(null);
    const requestId = nextPromptRequestId++;
    return new Promise((resolve) => {
      function finish(result: T | null) {
        if (!pending.delete(requestId)) return;
        source.removeListener("destroyed", cancel);
        resolve(result);
      }
      function cancel() {
        finish(null);
        if (workspaceIsActive()) {
          ui.send(`${DESKTOP_IPC_CHANNEL}:${kind}-prompt-cancelled`, requestId);
        }
      }
      pending.set(requestId, finish);
      source.once("destroyed", cancel);
      ui.send(`${DESKTOP_IPC_CHANNEL}:${kind}-prompt`, { ...prompt, requestId });
    });
  }

  const clearPendingPrompts = () => {
    for (const finish of pendingAuthPrompts.values()) finish(null);
    for (const finish of pendingMediaPrompts.values()) finish(null);
  };
  win.on("closed", clearPendingPrompts);

  ipcMain.handle(
    `${DESKTOP_IPC_CHANNEL}:auth-response`,
    (event: IpcMainInvokeEvent, requestId: unknown, creds: unknown) => {
      if (!isTrustedIpcSender(event, ui, expectedUiUrl)) {
        throw new Error("Rejected auth response from untrusted sender");
      }
      if (typeof requestId !== "number") return;
      const resolve = pendingAuthPrompts.get(requestId);
      if (!resolve) return;
      if (
        creds &&
        typeof creds === "object" &&
        "username" in creds &&
        typeof creds.username === "string" &&
        "password" in creds &&
        typeof creds.password === "string"
      ) {
        resolve({
          username: creds.username,
          password: creds.password,
        });
      } else {
        resolve(null);
      }
    },
  );

  ipcMain.handle(
    `${DESKTOP_IPC_CHANNEL}:display-media-response`,
    (event: IpcMainInvokeEvent, requestId: unknown, sel: unknown) => {
      if (!isTrustedIpcSender(event, ui, expectedUiUrl)) {
        throw new Error("Rejected display media response from untrusted sender");
      }
      if (typeof requestId !== "number") return;
      const resolve = pendingMediaPrompts.get(requestId);
      if (!resolve) return;
      if (sel && typeof sel === "object" && "sourceId" in sel && typeof sel.sourceId === "string") {
        resolve({
          sourceId: sel.sourceId,
          audio: "audio" in sel && Boolean(sel.audio),
        });
      } else {
        resolve(null);
      }
    },
  );
  const handlers: Pick<WebKomaRegistryOptions, "onAuthRequest" | "onDisplayMediaSelect"> = {
    onAuthRequest: (req) => {
      const source = getSource(req.komaId);
      if (!source) return null;
      return requestSourcePrompt("auth", pendingAuthPrompts, source, {
        host: req.host,
        port: req.port,
        realm: req.realm,
        isProxy: req.isProxy,
      });
    },
    onDisplayMediaSelect: async (req) => {
      const source = req.source;
      if (!source || source.isDestroyed() || !workspaceIsActive()) return null;
      const sources = await desktopCapturer.getSources({
        types: ["screen", "window"],
        thumbnailSize: { width: 320, height: 180 },
      });
      if (sources.length === 0 || source.isDestroyed() || !workspaceIsActive()) return null;
      const choice = await requestSourcePrompt("display-media", pendingMediaPrompts, source, {
        origin: req.origin,
        audioRequested: req.audioRequested,
        sources: sources.map((s) => ({
          id: s.id,
          name: s.name,
          kind: s.id.startsWith("screen:") ? "screen" : "window",
          thumbnailDataUrl: s.thumbnail.isEmpty() ? undefined : s.thumbnail.toDataURL(),
        })),
      });
      if (!choice) return null;
      const picked = sources.find((s) => s.id === choice.sourceId);
      if (!picked) return null;
      return {
        video: picked,
        ...(req.audioRequested && choice.audio ? { audio: "loopback" } : {}),
      };
    },
  };
  return { handlers, dispose: clearPendingPrompts };
}
