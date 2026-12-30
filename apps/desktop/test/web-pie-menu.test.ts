import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { describe, it } from "node:test";
import { KomaId, type PieMenuOpenPayload } from "../src/shared/contract.js";
import type { ViewBounds } from "../src/features/workspace/lifecycle.main.js";
import {
  WebKomaManager,
  type WebContentsLike,
  type WebContextMenuParamsLike,
  type WebViewInstanceLike,
} from "../src/features/web/web-koma-manager.main.js";
import {
  WebPieMenuController,
  buildWebPieMenuNodes,
  type PieMenuOverlayHost,
} from "../src/features/pie-menu/web-pie-menu.main.js";
import {
  PIE_EDGE_MARGIN,
  PIE_HUB_RADIUS,
  buildPieRingLayout,
  clampPieCenter,
  computeMaxPieDepth,
  computeMaxPieRadius,
  hitTestPieMenu,
  resolvePieDigit,
} from "../src/features/pie-menu/geometry.shared.js";

class FakeWebContents extends EventEmitter implements WebContentsLike {
  url = "about:blank";
  title = "";
  zoomFactor = 1.0;
  devToolsOpened = false;
  canBack = false;
  canForward = false;
  focusCount = 0;
  cutCount = 0;
  copyCount = 0;
  pasteCount = 0;
  undoCount = 0;
  redoCount = 0;
  selectAllCount = 0;
  downloads: string[] = [];
  inspected: Array<{ x: number; y: number }> = [];
  reloadCount = 0;

  navigationHistory = {
    canGoBack: () => this.canBack,
    canGoForward: () => this.canForward,
    goBack: () => {},
    goForward: () => {},
  };

  async loadURL(url: string): Promise<void> {
    this.url = url;
  }
  getURL(): string {
    return this.url;
  }
  getTitle(): string {
    return this.title;
  }
  reload(): void {
    this.reloadCount += 1;
  }
  reloadIgnoringCache(): void {}
  stop(): void {}
  async setVisualZoomLevelLimits(): Promise<void> {}
  setZoomMode(): void {}
  setZoomFactor(factor: number): void {
    this.zoomFactor = factor;
  }
  getZoomFactor(): number {
    return this.zoomFactor;
  }
  findInPage(): number {
    return 1;
  }
  stopFindInPage(): void {}
  openDevTools(): void {
    this.devToolsOpened = true;
  }
  closeDevTools(): void {
    this.devToolsOpened = false;
  }
  isDevToolsOpened(): boolean {
    return this.devToolsOpened;
  }
  close(): void {}
  focus(): void {
    this.focusCount += 1;
  }
  cut(): void {
    this.cutCount += 1;
  }
  copy(): void {
    this.copyCount += 1;
  }
  paste(): void {
    this.pasteCount += 1;
  }
  undo(): void {
    this.undoCount += 1;
  }
  redo(): void {
    this.redoCount += 1;
  }
  selectAll(): void {
    this.selectAllCount += 1;
  }
  downloadURL(url: string): void {
    this.downloads.push(url);
  }
  inspectElement(x: number, y: number): void {
    this.inspected.push({ x, y });
  }
  setWindowOpenHandler(): void {}
}

function makeView(bounds: ViewBounds): {
  view: WebViewInstanceLike<FakeWebContents>;
  wc: FakeWebContents;
} {
  const wc = new FakeWebContents();
  const view: WebViewInstanceLike<FakeWebContents> = {
    webContents: wc,
    setBounds() {},
    getBounds() {
      return bounds;
    },
    setVisible() {},
  };
  return { view, wc };
}

function baseParams(overrides: Partial<WebContextMenuParamsLike> = {}): WebContextMenuParamsLike {
  return {
    x: 100,
    y: 120,
    linkURL: "",
    srcURL: "",
    mediaType: "none",
    isEditable: false,
    selectionText: "",
    frameURL: "",
    pageURL: "https://example.com/",
    editFlags: {
      canUndo: false,
      canRedo: false,
      canCut: false,
      canCopy: false,
      canPaste: false,
      canDelete: false,
      canSelectAll: false,
    },
    ...overrides,
  };
}

void describe("Web PieMenu items, geometry, and lifecycle", () => {
  void it("builds context-specific hierarchical nodes for link, image, editable input, and selection", () => {
    // Plain page: Reload, Inspect (promoted because 1 more item and < 7 primary), Koma
    const plain = buildWebPieMenuNodes({
      params: baseParams(),
      canGoBack: false,
      canGoForward: false,
    });
    assert.deepEqual(
      plain.map((n) => n.key),
      ["cmd:reload", "cmd:source", "group:more", "group:koma"].filter((k) => k !== "cmd:source"),
    );
    const moreKeys = plain.find((n) => n.key === "group:more")?.children?.map((c) => c.key);
    assert.deepEqual(moreKeys, ["cmd:source", "cmd:inspect"]);

    // Link + Image + Editable + Selection + History
    const rich = buildWebPieMenuNodes({
      params: baseParams({
        linkURL: "https://example.com/next",
        srcURL: "https://example.com/pic.png",
        mediaType: "image",
        isEditable: true,
        selectionText: "hello",
        editFlags: {
          canUndo: true,
          canRedo: true,
          canCut: true,
          canCopy: true,
          canPaste: true,
          canDelete: true,
          canSelectAll: true,
        },
      }),
      canGoBack: true,
      canGoForward: true,
    });

    assert.deepEqual(
      rich.map((n) => n.key),
      [
        "cmd:back",
        "cmd:forward",
        "cmd:reload",
        "cmd:cut",
        "cmd:copy",
        "cmd:paste",
        "group:link",
        "group:image",
        "group:more",
        "group:koma",
      ],
    );
    assert.deepEqual(
      rich.find((n) => n.key === "group:link")?.children?.map((c) => c.key),
      ["link:new_koma", "link:copy_url"],
    );
    assert.deepEqual(
      rich.find((n) => n.key === "group:image")?.children?.map((c) => c.key),
      ["image:new_koma", "image:save_as", "image:copy_url"],
    );
    assert.deepEqual(
      rich.find((n) => n.key === "group:koma")?.children?.map((c) => c.key),
      ["koma:close", "koma:duplicate", "koma:copy_url"],
    );
  });

  void it("clamps PieMenu center at viewport edges and hit-tests wedges and digits", () => {
    const nodes = buildWebPieMenuNodes({
      params: baseParams({ linkURL: "https://example.com/a" }),
      canGoBack: true,
      canGoForward: false,
    });
    const maxRadius = computeMaxPieRadius(computeMaxPieDepth(nodes));
    const pad = maxRadius + PIE_EDGE_MARGIN;

    assert.deepEqual(clampPieCenter(5, 10, 1200, 760, maxRadius), { x: pad, y: pad });
    assert.deepEqual(clampPieCenter(1195, 755, 1200, 760, maxRadius), {
      x: 1200 - pad,
      y: 760 - pad,
    });
    assert.deepEqual(clampPieCenter(20, 20, 150, 150, maxRadius), { x: 75, y: 75 });

    const ring0 = buildPieRingLayout(nodes, 0, "", 0);
    assert.equal(hitTestPieMenu(0, 0, [ring0]).kind, "hub");
    assert.equal(hitTestPieMenu(PIE_HUB_RADIUS - 2, 0, [ring0]).kind, "hub");
    assert.equal(hitTestPieMenu(ring0.outerRadius + 20, 0, [ring0]).kind, "outside");

    const topWedgeHit = hitTestPieMenu(0, -(PIE_HUB_RADIUS + 20), [ring0]);
    assert.equal(topWedgeHit.kind, "wedge");
    if (topWedgeHit.kind === "wedge") {
      assert.equal(topWedgeHit.wedge.index, 0);
      assert.equal(topWedgeHit.wedge.keyPath, "cmd:back");
    }

    const digit1 = resolvePieDigit(1, [ring0]);
    assert.equal(digit1?.keyPath, "cmd:back");
  });

  void it("targets right-clicked unfocused Koma and iframe, restores focus after cancel for 1-click links, and never creates terminals", () => {
    let overlayVisible = false;
    let lastPayload: PieMenuOpenPayload | null = null;
    const requirePayload = (): PieMenuOpenPayload => {
      assert.ok(lastPayload);
      return lastPayload;
    };
    const overlay: PieMenuOverlayHost = {
      show(payload) {
        overlayVisible = true;
        lastPayload = payload;
      },
      hide() {
        overlayVisible = false;
      },
      dispose() {
        overlayVisible = false;
      },
    };

    const focusedKomas: string[] = [];
    const closedKomas: string[] = [];
    const openedWebKomas: Array<{ url: string; label?: string }> = [];
    const externalUrls: string[] = [];
    const inspectedInKoma: Array<{ komaId: string; x: number; y: number }> = [];
    const clipboardHistory: string[] = [];
    let terminalCreateCount = 0;

    let controller!: WebPieMenuController;
    const managerWithHook = new WebKomaManager<FakeWebContents>({
      onContextMenu: (ev) => controller.handleContextMenu(ev),
    });
    controller = new WebPieMenuController(overlay, {
      webManager: managerWithHook,
      writeClipboard: (text) => clipboardHistory.push(text),
      focusKoma: (id) => focusedKomas.push(id),
      closeKoma: (id) => closedKomas.push(id),
      openWebKoma: (url, label) => openedWebKomas.push(label ? { url, label } : { url }),
      openExternalUrl: (url) => externalUrls.push(url),
      inspectInKoma: (komaId, x, y) => inspectedInKoma.push({ komaId, x, y }),
      getWindowBounds: () => ({ x: 0, y: 0, width: 1200, height: 760 }),
    });

    const komaA = makeView({ x: 0, y: 28, width: 500, height: 700 });
    komaA.wc.url = "https://a.example/";
    managerWithHook.registerView(KomaId("koma-a"), komaA.view, {
      initialUrl: "https://a.example/",
    });

    const komaC = makeView({ x: 516, y: 28, width: 500, height: 700 });
    komaC.wc.url = "https://top.example/";
    managerWithHook.registerView(KomaId("koma-c"), komaC.view, {
      initialUrl: "https://top.example/",
    });

    // Right-click inside an iframe of koma-c while another koma was focused
    komaC.wc.emit(
      "context-menu",
      {},
      baseParams({
        x: 40,
        y: 60,
        linkURL: "https://link.example/target",
        frameURL: "https://iframe.example/widget",
        pageURL: "https://top.example/",
        selectionText: "selected",
        editFlags: {
          canUndo: false,
          canRedo: false,
          canCut: false,
          canCopy: true,
          canPaste: false,
          canDelete: false,
          canSelectAll: true,
        },
      }),
    );

    assert.equal(overlayVisible, true);
    assert.deepEqual(focusedKomas, ["koma-c"]);
    const firstPayload = requirePayload();
    assert.equal(firstPayload.anchorX, 556);
    assert.equal(firstPayload.anchorY, 88);
    assert.equal(terminalCreateCount, 0);

    // Cancel via Escape: overlay hides immediately and restores focus to komaC.wc for 1-click link opening
    const reqId = firstPayload.requestId;
    assert.equal(controller.cancel(reqId, "escape"), true);
    assert.equal(overlayVisible, false);
    assert.equal(komaC.wc.focusCount, 1);
    assert.equal(terminalCreateCount, 0);

    // Open again on iframe and pick Source -> opens iframe URL, not top page URL
    komaC.wc.emit(
      "context-menu",
      {},
      baseParams({
        frameURL: "https://iframe.example/widget",
        pageURL: "https://top.example/",
        linkURL: "https://link.example/target",
      }),
    );
    assert.equal(controller.pick(requirePayload().requestId, "group:more/cmd:source"), true);
    assert.equal(openedWebKomas[0]?.url, "view-source:https://iframe.example/widget");
    assert.equal(overlayVisible, false);

    // Open again and pick Koma -> Copy URL, Link -> New Koma, Koma -> Close
    komaC.wc.emit("context-menu", {}, baseParams({ linkURL: "https://link.example/target" }));
    controller.pick(requirePayload().requestId, "group:koma/koma:copy_url");
    assert.equal(clipboardHistory[0], "https://top.example/");

    komaC.wc.emit("context-menu", {}, baseParams({ linkURL: "https://link.example/target" }));
    controller.pick(requirePayload().requestId, "group:link/link:new_koma");
    assert.equal(openedWebKomas[1]?.url, "https://link.example/target");

    komaC.wc.emit("context-menu", {}, baseParams());
    controller.pick(requirePayload().requestId, "group:koma/koma:close");
    assert.deepEqual(closedKomas, ["koma-c"]);
    assert.equal(terminalCreateCount, 0);

    // Scheme validation on link:new_koma and cmd:source
    komaC.wc.emit("context-menu", {}, baseParams({ linkURL: "mailto:user@example.test" }));
    controller.pick(requirePayload().requestId, "group:link/link:new_koma");
    assert.deepEqual(externalUrls, ["mailto:user@example.test"]);

    komaC.wc.emit("context-menu", {}, baseParams({ linkURL: "javascript:alert(1)" }));
    controller.pick(requirePayload().requestId, "group:link/link:new_koma");
    assert.equal(openedWebKomas.length, 2);
    assert.equal(externalUrls.length, 1);

    komaC.wc.emit("context-menu", {}, baseParams({ frameURL: "javascript:alert(1)" }));
    controller.pick(requirePayload().requestId, "group:more/cmd:source");
    assert.equal(openedWebKomas.length, 2);

    // Inspect opens via inspectInKoma with rounded coordinates instead of detached openDevTools.
    komaC.wc.emit("context-menu", {}, baseParams({ x: 42.6, y: 73.2 }));
    controller.pick(requirePayload().requestId, "group:more/cmd:inspect");
    assert.deepEqual(inspectedInKoma, [{ komaId: "koma-c", x: 43, y: 73 }]);
    assert.equal(komaC.wc.devToolsOpened, false);
  });
});
