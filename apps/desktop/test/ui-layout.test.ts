import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  MIN_KOMA_WIDTH,
  MIN_PROPORTIONAL_WIDTH,
  computeDropIndex,
  computeGapX,
  computeResizeWidth,
  computeStripLayout,
  resolveKomaWidth,
  resolveSheetScrollDelta,
  revealScrollX,
  targetRevealScrollX,
  usableWidth,
  computeVisibleContentBounds,
} from "../src/features/sheet/layout.shared.js";
import {
  KomaId,
  MAX_KOMA_WIDTH,
  SheetId,
  toNativeCommandRequest,
  type DesktopKomaSnapshot,
} from "../src/shared/contract.js";
import { parseDesktopCommand } from "../src/platform/ipc-validators.js";
import { ViewLifecycleManager } from "../src/features/workspace/lifecycle.main.js";
import {
  WorkspaceReconciler,
  formatProfileLabel,
  formatWindowTitle,
} from "../src/features/workspace/reconciler.main.js";

function makeKoma(
  id: string,
  widthKind: "fixed" | "proportional",
  widthValue: number,
  maximized = false,
): DesktopKomaSnapshot {
  return {
    id: KomaId(id),
    label: id,
    kind: "terminal",
    detail: "~/projects",
    headerPrimary: id,
    headerSecondary: "~/projects",
    widthKind,
    widthValue,
    maximized,
    komaApiEnabled: false,
  };
}

function makeReconcilerFixture(options?: {
  profileLabel?: string;
  getMode?: () => "content-input" | "koma-mode" | "width-mode" | "overview";
  getSheetLabel?: () => string;
  onUpdate?: (revealFocused?: boolean) => void;
  onCommand?: (req: unknown) => void;
  onTitle?: (title: string) => void;
}) {
  const uiWc = { isFocused: () => true, focus: () => {}, send: () => {} };
  const snap = () => ({
    mode: options?.getMode?.() ?? ("content-input" as const),
    activeSheetIndex: 0,
    sheets: [
      {
        id: SheetId("s1"),
        label: options?.getSheetLabel?.() ?? "Main",
        focusedKomaId: KomaId("k1"),
        komas: [makeKoma("k1", "fixed", 600), makeKoma("k2", "fixed", 600)],
      },
    ],
    drawer: [],
    notifications: [],
    statuses: [],
    config: {
      defaultGap: 10,
      defaultRadius: 0,
      centerFocused: "never" as const,
      webZoom: 1,
      webSearchEngine: "duckduckgo" as const,
      themeAppearance: "dark" as const,
      vimiumEnabled: true,
      vimiumIgnoredHosts: [],
      vimiumHintCharacters: "",
      cacheThumbnails: true,
      workspaceShortcuts: [],
      komaShortcuts: [],
      overviewShortcuts: [],
      widthShortcuts: [],
      terminalCopyOnSelect: false,
      terminalFontFamily: [],
      terminalFontFamilyBold: [],
      terminalFontSize: 13,
      terminalCellHeightScale: 1,
      terminalCellHeightPixels: 0,
      terminalLigatures: true,
      actionLabels: {},
      shortcutHelp: [],
    },
  });
  return new WorkspaceReconciler({
    win: {
      isDestroyed: () => false,
      isVisible: () => true,
      isFocused: () => true,
      setTitle: (title: string) => options?.onTitle?.(title),
    },
    profileLabel: options?.profileLabel ?? "Default",
    sessionId: "sess",
    native: { getDesktopWorkspace: snap },
    stack: {
      active: { group: {}, contentBoundsByKomaId: new Map(), strip: { webContents: uiWc } },
      overlay: { webContents: uiWc },
      modal: false,
      previousId: undefined,
      contentBoundsByKomaId: () => new Map(),
      update: (_s: unknown, _b: unknown, _h: unknown, revealFocused?: boolean) => {
        options?.onUpdate?.(revealFocused);
      },
    },
    webRegistry: {
      failedWebUrls: new Map(),
      ensureView: () => {},
      webManager: { getState: () => undefined },
      bridges: {
        setVimiumOverride: () => {},
        enableKomaApi: () => {},
        isVimiumEnabled: () => true,
      },
      reparentToActiveLayer: () => {},
      views: new ViewLifecycleManager({
        partition: "test",
        createView: () => {
          throw new Error("Unexpected view creation");
        },
      }),
      getRawView: () => undefined,
    },
    terminals: {
      listKomaIds: () => [],
      updateOverlay: () => {},
      closeTerminal: () => false,
    },
    overview: { isNativeHidden: () => false, captureBackground: () => {}, prune: () => {} },
    getDefaultBounds: () => ({ x: 0, y: 0, width: 800, height: 600, dpiScale: 1 }),
    executeCommand: (req) => options?.onCommand?.(req),
  });
}

void describe("UI layout and strip calculation", () => {
  void it("fits 2-way proportional split (0.5 / 0.5) exactly in both narrow and wide viewports", () => {
    const gap = 12;
    const komas = [makeKoma("k1", "proportional", 0.5), makeKoma("k2", "proportional", 0.5)];

    for (const viewportWidth of [680, 1280, 2560]) {
      const layout = computeStripLayout(komas, viewportWidth, gap);
      assert.equal(layout.items.length, 2);
      assert.ok(layout.items[0] && layout.items[1]);
      assert.equal(layout.items[0].x, gap);
      assert.equal(layout.items[1].x, layout.items[0].endX + gap);
      assert.equal(layout.totalWidth, viewportWidth);
      assert.equal(layout.items[0].width, layout.items[1].width);
    }
  });

  void it("clamps proportional width to MIN_PROPORTIONAL_WIDTH on ultra-narrow viewports", () => {
    const gap = 16;
    const narrowWidth = resolveKomaWidth(
      makeKoma("k1", "proportional", 0.25),
      usableWidth(420, gap),
      gap,
    );
    assert.equal(narrowWidth, MIN_PROPORTIONAL_WIDTH);
  });

  void it("resolves fixed, proportional, and maximized widths", () => {
    const gap = 10;
    const usable = usableWidth(1020, gap); // 1000
    assert.equal(resolveKomaWidth(makeKoma("k1", "fixed", 640), usable, gap), 640);
    assert.equal(resolveKomaWidth(makeKoma("k2", "fixed", 100), usable, gap), MIN_KOMA_WIDTH);
    assert.equal(resolveKomaWidth(makeKoma("k3", "fixed", 9000), usable, gap), MAX_KOMA_WIDTH);
    assert.equal(resolveKomaWidth(makeKoma("k4", "fixed", 500, true), usable, gap), 1000);
  });

  void it("applies center_focused modes (never, on-overflow, always) without jitter", () => {
    const gap = 10;
    const komas = [
      makeKoma("k1", "fixed", 500),
      makeKoma("k2", "fixed", 500),
      makeKoma("k3", "fixed", 500),
    ];
    const layout = computeStripLayout(komas, 1000, gap);

    // k1 is already fully visible at scroll=0 -> never and on-overflow stay at null, always centers (clamped to 0)
    assert.equal(targetRevealScrollX(layout, "k1", 0, gap, "never"), null);
    assert.equal(targetRevealScrollX(layout, "k1", 0, gap, "on-overflow"), null);
    assert.equal(targetRevealScrollX(layout, "k1", 0, gap, "always"), 0);

    // k2 is partially overflowing at scroll=0 (ends at 10 + 500 + 10 + 500 + 10 = 1030 > 1000)
    const neverK2 = targetRevealScrollX(layout, "k2", 0, gap, "never");
    const overflowK2 = targetRevealScrollX(layout, "k2", 0, gap, "on-overflow");
    const alwaysK2 = targetRevealScrollX(layout, "k2", 0, gap, "always");
    assert.equal(neverK2, 30);
    assert.equal(overflowK2, 270); // center of [520..1020] is 770 -> 770 - 500 = 270
    assert.equal(alwaysK2, 270);

    // Wide koma covering viewport avoids jitter
    assert.equal(revealScrollX(100, 1300, 200, 1000), null);
  });

  void it("computes drag resize clamping, reorder drop index, and horizontal wheel delta", () => {
    assert.equal(computeResizeWidth(640, -500), MIN_KOMA_WIDTH);
    assert.equal(computeResizeWidth(640, 200), 840);
    assert.equal(computeResizeWidth(4000, 500), MAX_KOMA_WIDTH);

    const komas = [makeKoma("k1", "fixed", 400), makeKoma("k2", "fixed", 400)];
    const layout = computeStripLayout(komas, 1200, 10);
    // k1: [10..410] mid=210, k2: [420..820] mid=620
    assert.equal(computeDropIndex(layout.items, 100), 0);
    assert.equal(computeDropIndex(layout.items, 300), 1);
    assert.equal(computeDropIndex(layout.items, 700), 2);
    assert.equal(computeGapX(layout.items, 1, 10), 415);

    assert.equal(resolveSheetScrollDelta(24, 0, false), 24);
    assert.equal(resolveSheetScrollDelta(0, 48, false), 0);
    assert.equal(resolveSheetScrollDelta(0, 48, true), 48);
    assert.equal(resolveSheetScrollDelta(12, -30, true), -30);
    assert.equal(resolveSheetScrollDelta(-25, 10, true), -25);
    // Line and page wheel delta modes scale to pixels.
    assert.equal(resolveSheetScrollDelta(0, 3, true, 1, 1000), 96);
    assert.equal(resolveSheetScrollDelta(0, 1, true, 2, 1000), 1000);
    assert.equal(resolveSheetScrollDelta(2, 0, false, 1, 1000), 64);
  });

  void it("requires stable IDs for notification and status commands", () => {
    assert.throws(() => parseDesktopCommand({ op: "focus-notification-source" }), /notificationId/);
    assert.throws(() => parseDesktopCommand({ op: "focus-status-source", index: 0 }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "clear-active-status" }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "clear-completed-status" }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "focus-koma", komaId: "bad id!" }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "focus-koma", komaId: "k1", extra: 1 }));
  });

  void it("preserves client-only reveal: false on focus-koma and resolves resize usableWidth on N-API conversion", () => {
    const parsed = parseDesktopCommand({ op: "focus-koma", komaId: "k2", reveal: false });
    assert.deepEqual(parsed, { op: "focus-koma", komaId: "k2", reveal: false });
    if (parsed.op === "focus-koma") {
      assert.deepEqual(toNativeCommandRequest(parsed), { op: "focus-koma", komaId: "k2" });
    }
    const keyboardParsed = parseDesktopCommand({ op: "focus-koma", komaId: "k2" });
    assert.deepEqual(keyboardParsed, { op: "focus-koma", komaId: "k2" });
    const resizeParsed = parseDesktopCommand({ op: "resize-focused-koma", step: 1 });
    assert.deepEqual(resizeParsed, { op: "resize-focused-koma", step: 1 });
    if (resizeParsed.op === "resize-focused-koma") {
      assert.deepEqual(toNativeCommandRequest(resizeParsed, 980), {
        op: "resize-focused-koma",
        step: 1,
        usableWidth: 980,
      });
    }
  });

  void it("suppresses horizontal reveal on pointer-driven focusWorkspaceKoma and queued changes", async () => {
    const calls: { reveal: boolean | undefined }[] = [];
    const commands: unknown[] = [];
    const reconciler = makeReconcilerFixture({
      onUpdate: (reveal) => calls.push({ reveal }),
      onCommand: (req) => commands.push(req),
    });

    reconciler.focusWorkspaceKoma(KomaId("k2"));
    assert.deepEqual(commands, [{ op: "focus-koma", komaId: "k2", reveal: false }]);

    reconciler.scheduleChange(false);
    await Promise.resolve();
    assert.deepEqual(calls, [{ reveal: false }]);

    // Subsequent queued keyboard change still reveals.
    reconciler.scheduleChange(false);
    reconciler.scheduleChange(true);
    await Promise.resolve();
    assert.deepEqual(calls, [{ reveal: false }, { reveal: true }]);
  });

  void it("updates the window title with profile, sheet label, and mode only when changed", () => {
    assert.equal(formatProfileLabel("default", false), "Default");
    assert.equal(formatProfileLabel("work", false), "work");
    assert.equal(formatProfileLabel("work", true), "Private");
    assert.equal(formatProfileLabel(undefined, false), "Private");

    assert.equal(formatWindowTitle("Default", "content-input"), "Koma [Default] — CONTENT INPUT");
    assert.equal(
      formatWindowTitle("Default", "content-input", "Main"),
      "Koma [Default / Main] — CONTENT INPUT",
    );
    assert.equal(formatWindowTitle("work", "koma-mode", "Docs"), "Koma [work / Docs] — KOMA MODE");
    assert.equal(
      formatWindowTitle("Private", "width-mode", "Sheet 1"),
      "Koma [Private / Sheet 1] — WIDTH MODE",
    );
    assert.equal(formatWindowTitle("Default", "overview", ""), "Koma [Default] — OVERVIEW");

    const titles: string[] = [];
    let mode: "content-input" | "koma-mode" | "width-mode" | "overview" = "content-input";
    let sheetLabel = "Main";
    const reconciler = makeReconcilerFixture({
      profileLabel: "work",
      getMode: () => mode,
      getSheetLabel: () => sheetLabel,
      onTitle: (title) => titles.push(title),
    });

    reconciler.sync();
    reconciler.sync(); // duplicate title must not re-invoke setTitle
    sheetLabel = "Docs";
    reconciler.sync();
    mode = "koma-mode";
    reconciler.sync();
    mode = "width-mode";
    reconciler.sync();
    mode = "overview";
    reconciler.sync();
    mode = "content-input";
    reconciler.sync();

    assert.deepEqual(titles, [
      "Koma [work / Main] — CONTENT INPUT",
      "Koma [work / Docs] — CONTENT INPUT",
      "Koma [work / Docs] — KOMA MODE",
      "Koma [work / Docs] — WIDTH MODE",
      "Koma [work / Docs] — OVERVIEW",
      "Koma [work / Docs] — CONTENT INPUT",
    ]);
  });

  void it("surfaces unexpected errors inside reconciler.sync instead of swallowing them", () => {
    const broken = makeReconcilerFixture({
      onUpdate: () => {
        throw new TypeError("unexpected render bug");
      },
    });
    assert.throws(() => broken.sync(), { name: "TypeError", message: "unexpected render bug" });
  });
});

void it("keeps partially visible native surfaces in Sheet coordinates", () => {
  const bounds = { x: 0, y: 0, width: 500, height: 400, dpiScale: 2 };
  const layout = computeStripLayout(
    [makeKoma("a", "fixed", 600), makeKoma("b", "fixed", 600)],
    500,
    10,
  );
  const first = computeVisibleContentBounds(layout, 0, 10, bounds);
  const moving = computeVisibleContentBounds(layout, 300, 10, bounds);
  assert.deepEqual([...first.keys()], ["a"]);
  assert.deepEqual([...moving.keys()], ["a", "b"]);
  assert.deepEqual(moving.get(KomaId("a")), first.get(KomaId("a")));
  assert.deepEqual([...computeVisibleContentBounds(layout, 650, 10, bounds).keys()], ["b"]);
});
