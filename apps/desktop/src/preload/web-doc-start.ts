import { contextBridge, ipcRenderer, webFrame } from "electron";

if (window.top === window) {
  // Route alert, confirm, and prompt through Koma's in-app modal. Keep IPC in the isolated world.
  contextBridge.executeInMainWorld({
    func: (
      alertFn: (message: string) => void,
      confirmFn: (message: string) => boolean,
      promptFn: (message: string, initial: string) => string | null,
    ) => {
      window.alert = (message: unknown = "") => {
        alertFn(String(message));
      };
      window.confirm = (message: unknown = "") => confirmFn(String(message));
      window.prompt = (message: unknown = "", initial: unknown = "") =>
        promptFn(String(message), String(initial));
    },
    args: [
      (message: string) => {
        ipcRenderer.sendSync("koma:web-alert", message);
      },
      (message: string) => Boolean(ipcRenderer.sendSync("koma:web-confirm", message)),
      (message: string, initial: string) => {
        const result: unknown = ipcRenderer.sendSync("koma:web-prompt", message, initial);
        return typeof result === "string" ? result : null;
      },
    ],
  });
  const script: unknown = ipcRenderer.sendSync("koma:web-doc-start");
  if (typeof script === "string" && script.length > 0) {
    void webFrame.executeJavaScript(script).catch(() => {});
  }
}

// Forward trusted Alt+wheel gestures from Web Komas (including cross-origin iframes) to the strip.
window.addEventListener(
  "wheel",
  (event: WheelEvent) => {
    if (!event.isTrusted || !event.altKey || event.ctrlKey || event.metaKey) return;
    const raw = Math.abs(event.deltaY) >= Math.abs(event.deltaX) ? event.deltaY : event.deltaX;
    const scale =
      event.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? 32
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? window.innerWidth
          : 1;
    const delta = raw * scale;
    if (!Number.isFinite(delta) || delta === 0) return;
    event.preventDefault();
    event.stopPropagation();
    ipcRenderer.send("koma:web-alt-scroll", delta);
  },
  { passive: false, capture: true },
);
