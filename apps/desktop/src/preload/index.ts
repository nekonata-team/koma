import { contextBridge, ipcRenderer, webUtils } from "electron";
import {
  DESKTOP_IPC_CHANNEL,
  MAX_CANDIDATE_QUERY_LEN,
  PIE_MENU_IPC_CHANNEL,
  type KomaDesktopApi,
  type KomaPieMenuApi,
  type OverviewRevisions,
  type PieMenuCancelReason,
  type PieMenuOpenPayload,
} from "../platform/ipc.js";
import type { DesktopCommand, OverlayShortcut } from "../features/workspace/commands.shared.js";
import type { TerminalFrame } from "../platform/generated/native.js";
import { isValidKomaId, type KomaId } from "../shared/ids.js";

const CHANNEL = DESKTOP_IPC_CHANNEL;
const PIE_MENU_CHANNEL = PIE_MENU_IPC_CHANNEL;

const api: KomaDesktopApi = {
  getInfo: () => ipcRenderer.invoke(CHANNEL, "get-info"),
  ping: (message: string) => ipcRenderer.invoke(CHANNEL, "ping", message),
  validateProfileId: (raw: string) => ipcRenderer.invoke(CHANNEL, "validate-profile-id", raw),
  validateKomaId: (raw: string) => ipcRenderer.invoke(CHANNEL, "validate-koma-id", raw),
  getWorkspace: () => ipcRenderer.invoke(CHANNEL, "get-workspace"),
  onWorkspaceChanged: (listener: () => void) => {
    const event = `${CHANNEL}:workspace-changed`;
    const wrapped = () => listener();
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  onWorkspaceShortcut: (listener: (action: OverlayShortcut) => void) => {
    const event = `${CHANNEL}:workspace-shortcut`;
    const wrapped = (_event: unknown, action: OverlayShortcut) => listener(action);
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  onToastStack: (listener) => {
    const channel = `${CHANNEL}:toast-stack`;
    const wrapped = (_event: unknown, stack: Parameters<typeof listener>[0]) => listener(stack);
    ipcRenderer.on(channel, wrapped);
    ipcRenderer.send(`${CHANNEL}:subscribe-toast-stack`);
    return () => ipcRenderer.removeListener(channel, wrapped);
  },
  toastAction: (id, action) => ipcRenderer.send(`${CHANNEL}:toast-action`, id, action),
  showToast: (message) => ipcRenderer.send(`${CHANNEL}:show-toast`, message),
  onWebPrompt: (listener) => {
    const channel = `${CHANNEL}:web-prompt`;
    const wrapped = (_event: unknown, prompt: Parameters<typeof listener>[0]) => listener(prompt);
    ipcRenderer.on(channel, wrapped);
    return () => ipcRenderer.removeListener(channel, wrapped);
  },
  resolveWebPrompt: (id, value) => ipcRenderer.send(`${CHANNEL}:web-prompt-response`, id, value),
  onAuthPrompt: (listener) => {
    const event = `${CHANNEL}:auth-prompt`;
    const wrapped = (_event: unknown, prompt: Parameters<typeof listener>[0]) => listener(prompt);
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  onAuthPromptCancelled: (listener) => {
    const event = `${CHANNEL}:auth-prompt-cancelled`;
    const wrapped = (_event: unknown, requestId: number) => listener(requestId);
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  resolveAuthPrompt: (requestId, credentials) =>
    ipcRenderer.invoke(`${CHANNEL}:auth-response`, requestId, credentials),
  onDisplayMediaPrompt: (listener) => {
    const event = `${CHANNEL}:display-media-prompt`;
    const wrapped = (_event: unknown, prompt: Parameters<typeof listener>[0]) => listener(prompt);
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  onDisplayMediaPromptCancelled: (listener) => {
    const event = `${CHANNEL}:display-media-prompt-cancelled`;
    const wrapped = (_event: unknown, requestId: number) => listener(requestId);
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  resolveDisplayMediaPrompt: (requestId, selection) =>
    ipcRenderer.invoke(`${CHANNEL}:display-media-response`, requestId, selection),
  terminalSurface: (komaId, action) =>
    ipcRenderer.invoke(CHANNEL, "terminal-surface", komaId, action),
  reportTerminalMetrics: (metrics) => ipcRenderer.send(CHANNEL + ":terminal-metrics", metrics),
  onTerminalFrame: (listener) => {
    const event = `${CHANNEL}:terminal-frame`;
    const wrapped = (_event: unknown, komaId: KomaId, frame: TerminalFrame) =>
      listener(komaId, frame);
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  onTerminalScreenshotRequest: (listener) => {
    const event = `${CHANNEL}:terminal-screenshot-request`;
    const wrapped = (_event: unknown, requestId: number, frame: TerminalFrame) =>
      listener(requestId, frame);
    ipcRenderer.on(event, wrapped);
    return () => ipcRenderer.removeListener(event, wrapped);
  },
  resolveTerminalScreenshot: (requestId, result) =>
    ipcRenderer.send(`${CHANNEL}:terminal-screenshot-response`, requestId, result),
  setOverlay: (state) => ipcRenderer.invoke(CHANNEL, "set-overlay", state),
  onStrip: (listener) => {
    ipcRenderer.on(CHANNEL + ":strip", (_, ...args: Parameters<typeof listener>) =>
      listener(...args),
    );
  },
  centerFocused: () => ipcRenderer.send(CHANNEL + ":center"),
  scrollStrip: (delta) => ipcRenderer.send(CHANNEL + ":scroll", delta),
  showWebMenu: (komaId) => ipcRenderer.send(CHANNEL + ":web-menu", komaId),
  previewResize: (komaId, width) => ipcRenderer.send(CHANNEL + ":resize-preview", komaId, width),
  onOverviewScroll: (listener) => {
    ipcRenderer.on(CHANNEL + ":overview-scroll", (_, x: number) => listener(x));
  },
  paletteCandidates: (query, profiles) =>
    query.length > MAX_CANDIDATE_QUERY_LEN
      ? Promise.resolve([])
      : ipcRenderer.invoke(CHANNEL, profiles ? "profile-candidates" : "palette-candidates", query),
  openPrivateWorkspace: () => ipcRenderer.invoke(CHANNEL, "open-private-workspace"),
  openProfile: (raw, create) =>
    ipcRenderer.invoke(CHANNEL, create ? "new-profile" : "switch-profile", raw),
  executeCommand: (req: DesktopCommand) => ipcRenderer.invoke(CHANNEL, "execute-command", req),
  prepareOverview: (
    visibleKomaIds: KomaId[],
    transitionSeq: number,
    knownRevisions?: OverviewRevisions,
  ) =>
    ipcRenderer.invoke(CHANNEL, "prepare-overview", visibleKomaIds, transitionSeq, knownRevisions),
  setOverviewNativeHidden: (hidden: boolean, transitionSeq: number) =>
    ipcRenderer.invoke(CHANNEL, "set-overview-native-hidden", hidden, transitionSeq),
};

// Resolve File objects in the isolated world so paths stay out of the page.
window.addEventListener("dragover", (e) => {
  if (
    e.target instanceof HTMLCanvasElement &&
    e.target.dataset.terminalId &&
    e.dataTransfer?.types.includes("Files")
  ) {
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
  }
});
window.addEventListener("drop", (e) => {
  if (!(e.target instanceof HTMLCanvasElement)) return;
  const id = e.target.dataset.terminalId;
  const files = Array.from(e.dataTransfer?.files ?? []);
  if (!id || !isValidKomaId(id) || files.length === 0) return;
  e.preventDefault();
  const paths = files.map((file) => webUtils.getPathForFile(file)).filter(Boolean);
  if (paths.length === 0) return;
  void (async () => {
    for (const path of paths) {
      try {
        // Write dropped paths to the PTY in drop order.
        // oxlint-disable-next-line no-await-in-loop
        await api.terminalSurface(id, { kind: "drop-file", path });
      } catch (err: unknown) {
        console.warn(err);
      }
    }
  })();
});

const pieMenuApi: KomaPieMenuApi = {
  onOpen: (listener: (payload: PieMenuOpenPayload) => void) => {
    const wrapped = (_event: unknown, payload: PieMenuOpenPayload) => listener(payload);
    ipcRenderer.on(`${PIE_MENU_CHANNEL}:open`, wrapped);
    return () => ipcRenderer.removeListener(`${PIE_MENU_CHANNEL}:open`, wrapped);
  },
  onClose: (listener: () => void) => {
    const wrapped = () => listener();
    ipcRenderer.on(`${PIE_MENU_CHANNEL}:close`, wrapped);
    return () => ipcRenderer.removeListener(`${PIE_MENU_CHANNEL}:close`, wrapped);
  },
  pick: (requestId: number, keyPath: string) =>
    ipcRenderer.invoke(PIE_MENU_CHANNEL, "pick", requestId, keyPath),
  cancel: (requestId: number, reason: PieMenuCancelReason) =>
    ipcRenderer.invoke(PIE_MENU_CHANNEL, "cancel", requestId, reason),
};

contextBridge.exposeInMainWorld("komaDesktop", api);
contextBridge.exposeInMainWorld("komaPieMenu", pieMenuApi);
