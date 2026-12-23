import { contextBridge, ipcRenderer, webFrame } from "electron";

if (window.top === window) {
  // Electron supplies alert and confirm but throws for prompt. Keep IPC in the isolated world.
  contextBridge.executeInMainWorld({
    func: (ask: (message: string, initial: string) => string | null) => {
      window.prompt = (message: unknown = "", initial: unknown = "") =>
        ask(String(message), String(initial));
    },
    args: [
      (message: string, initial: string) =>
        ipcRenderer.sendSync("koma:web-prompt", message, initial),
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
