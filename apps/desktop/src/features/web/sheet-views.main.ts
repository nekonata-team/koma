import type { WebContentsView } from "electron";
import type { SheetStack } from "../sheet/sheet-stack.main.js";
import type {
  ViewBounds,
  ViewContainerLike,
  WebViewHandleLike,
} from "../workspace/lifecycle.main.js";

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
