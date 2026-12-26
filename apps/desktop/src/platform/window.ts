import { BrowserWindow, WebContentsView, session } from "electron";
import type { SheetStack } from "../features/sheet/sheet-stack.main.js";
import type {
  ViewBounds,
  ViewContainerLike,
  WebViewHandleLike,
} from "../features/workspace/lifecycle.main.js";
import { WEB_CONTENT_PREFERENCES } from "../shared/contract.js";
import { resolveDesktopAssetPath } from "./paths.js";

export { overlayUiUrl, stripUiUrl } from "./paths.js";

export function createMainWindow(options?: { show?: boolean; title?: string }): BrowserWindow {
  const win = new BrowserWindow({
    title: options?.title ?? "Koma",
    show: options?.show ?? process.env.KOMA_HEADLESS !== "1",
    width: 1200,
    height: 760,
    minWidth: 640,
    minHeight: 400,
    backgroundColor: "#16171b",
    ...(process.platform !== "darwin" ? { icon: resolveDesktopAssetPath("icon_1024.png") } : {}),
    webPreferences: WEB_CONTENT_PREFERENCES,
  });

  win.webContents.on("will-navigate", (event) => {
    event.preventDefault();
  });
  win.webContents.setWindowOpenHandler(() => ({ action: "deny" }));

  return win;
}

export function createIsolatedWebView(
  partition: string,
  createOptions?: { webPreferences?: Electron.WebPreferences; webContents?: Electron.WebContents },
): WebContentsView {
  const browsing = session.fromPartition(partition);
  // The Profile configures permissions on this shared Session before creating views.
  const view = new WebContentsView({
    ...(createOptions?.webContents ? { webContents: createOptions.webContents } : {}),
    webPreferences: {
      ...createOptions?.webPreferences,
      ...WEB_CONTENT_PREFERENCES,
      session: browsing,
    },
  });
  view.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  return view;
}

const rawViews = new WeakMap<WebViewHandleLike, WebContentsView>();

export function wrapWebContentsView(view: WebContentsView): WebViewHandleLike {
  const handle: WebViewHandleLike = {
    setBounds(bounds: ViewBounds) {
      const x = Math.ceil(bounds.x);
      const y = Math.ceil(bounds.y);
      view.setBounds({
        x,
        y,
        width: Math.max(0, Math.floor(bounds.x + bounds.width) - x),
        height: Math.max(0, Math.floor(bounds.y + bounds.height) - y),
      });
    },
    setVisible(visible: boolean) {
      view.setVisible(visible);
    },
    close() {
      view.webContents?.close();
    },
  };
  rawViews.set(handle, view);
  return handle;
}

export function sheetContainer(stack: SheetStack): ViewContainerLike {
  return {
    addChildView(view: WebViewHandleLike) {
      const raw = rawViews.get(view);
      if (raw) {
        stack.active.group.addChildView(raw);
      }
    },
    removeChildView(view: WebViewHandleLike) {
      const raw = rawViews.get(view);
      if (raw) {
        for (const { group } of stack.layers) group.removeChildView(raw);
      }
    },
  };
}
