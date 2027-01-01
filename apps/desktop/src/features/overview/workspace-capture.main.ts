import { join } from "node:path";
import { OverviewCaptureCoordinator } from "./capture-coordinator.main.js";
import { createOverviewDiskCache } from "./disk-cache.main.js";
import type { SheetStack } from "../sheet/sheet-stack.main.js";
import type { WebKomaRegistry } from "../web/web-koma-registry.main.js";
import { KomaId, type DesktopWorkspaceSnapshot } from "../../platform/contract.js";

export function createWorkspaceCapture(
  stack: SheetStack,
  webRegistry: WebKomaRegistry,
  sync: () => void,
  stateDir: string | undefined | null,
  cacheThumbnails: boolean,
) {
  async function captureView(komaId: KomaId, kind?: "web" | "terminal") {
    const raw = webRegistry.getRawView(komaId);
    if (kind && kind !== (raw ? "web" : "terminal")) return null;
    let image: Electron.NativeImage;
    if (raw) {
      image = await raw.webContents.capturePage();
    } else {
      const frame = stack.active.contentBoundsByKomaId.get(komaId);
      if (!frame) return null;
      image = await stack.active.strip.webContents.capturePage({
        x: Math.round(frame.x),
        y: Math.round(frame.y),
        width: Math.round(frame.width),
        height: Math.round(frame.height),
      });
    }
    return image.isEmpty() ? null : image;
  }

  const overviewDiskCache = stateDir
    ? createOverviewDiskCache(join(stateDir, "thumbnails"))
    : undefined;

  const overview = new OverviewCaptureCoordinator({
    isViewVisible: (komaId) => {
      if (stack.active.contentBoundsByKomaId.has(komaId) && !webRegistry.hasRawView(komaId))
        return true;
      const snap = webRegistry.views.getSnapshot(komaId);
      return Boolean(
        snap && !snap.disposed && snap.state === "active" && snap.visibility === "visible",
      );
    },
    captureView: async (komaId) => {
      const image = await captureView(komaId);
      if (!image) return null;
      const { width } = image.getSize();
      const thumb = width > 960 ? image.resize({ width: 960, quality: "good" }) : image;
      return `data:image/jpeg;base64,${thumb.toJPEG(80).toString("base64")}`;
    },
    setNativeViewsHidden: (hidden) => {
      webRegistry.views.setOverviewHidden(hidden);
      if (!hidden) queueMicrotask(() => sync());
    },
    diskCache: overviewDiskCache,
    diskCacheEnabled: cacheThumbnails,
  });

  function restore(snapshot: DesktopWorkspaceSnapshot) {
    const validOverviewKomaIds = new Set<KomaId>();
    for (const sheet of snapshot.sheets) {
      for (const koma of sheet.komas) validOverviewKomaIds.add(koma.id);
    }
    for (const koma of snapshot.drawer) validOverviewKomaIds.add(koma.id);
    overview.restoreFromDisk(validOverviewKomaIds);
  }
  return { overview, captureView, restore };
}
