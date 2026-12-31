import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, it } from "node:test";
import {
  ViewLifecycleManager,
  type WebViewHandleLike,
} from "../src/features/workspace/lifecycle.main.js";
import { OverviewCaptureCoordinator } from "../src/features/overview/capture-coordinator.main.js";
import { createOverviewDiskCache } from "../src/features/overview/disk-cache.main.js";
import {
  DEFAULT_OVERVIEW_SCALE,
  collectVisibleKomaIds,
  computeOverviewCameraTarget,
  computeOverviewDropTarget,
  computeOverviewSheetYTop,
  computeWorldTransform,
  didOverviewFocusMove,
  screenToWorld,
  stepOverviewCamera,
  zoomOverviewAtPoint,
} from "../src/features/overview/overview.ui.js";
import { computeStripLayout } from "../src/features/sheet/layout.shared.js";
import { validateIpcRequest } from "../src/platform/ipc-validators.js";
import {
  KomaId,
  SheetId,
  type DesktopKomaSnapshot,
  type DesktopSheetSnapshot,
  type OverviewRevisions,
} from "../src/shared/contract.js";

const k1 = KomaId("k1");
const k2 = KomaId("k2");
const k3 = KomaId("k3");
const closedId = KomaId("closed");
const liveId = KomaId("live");

function makeKoma(
  id: string,
  kind: "terminal" | "web" = "web",
  widthKind: "fixed" | "proportional" = "fixed",
  widthValue = 600,
): DesktopKomaSnapshot {
  return {
    id: KomaId(id),
    label: id,
    kind,
    detail: kind === "web" ? `https://example.com/${id}` : "~/projects",
    headerPrimary: id,
    headerSecondary: "",
    widthKind,
    widthValue,
    maximized: false,
    komaApiEnabled: false,
  };
}

function makeSheet(
  id: string,
  komas: DesktopKomaSnapshot[],
  focusedKomaId: string | null = komas[0]?.id ?? null,
): DesktopSheetSnapshot {
  return {
    id: SheetId(id),
    label: id,
    focusedKomaId: focusedKomaId === null ? null : KomaId(focusedKomaId),
    komas,
  };
}

void describe("UI Overview continuous zoom, capture, and resilience", () => {
  void it("preserves exact normal-view coordinates at t=0 and produces intermediate frames during zoom", () => {
    const sheets = [
      makeSheet("sheet-1", [makeKoma("k1"), makeKoma("k2"), makeKoma("k3")]),
      makeSheet("sheet-2", [makeKoma("k4", "terminal")]),
    ];
    const viewportWidth = 1200;
    const viewportHeight = 760;
    const scrollLeft = 180;
    const gap = 10;

    const normalTarget = computeOverviewCameraTarget({
      inOverview: false,
      sheets,
      activeSheetIndex: 0,
      viewportWidth,
      viewportHeight,
      scrollLeft,
      gap,
      scale: DEFAULT_OVERVIEW_SCALE,
      panOffset: { x: 0, y: 0 },
    });
    assert.equal(normalTarget.t, 0);
    assert.equal(normalTarget.camScale, 1.0);

    const normalTransform = computeWorldTransform(normalTarget, viewportWidth, viewportHeight);
    assert.equal(normalTransform.scale, 1.0);
    assert.equal(normalTransform.tx, -scrollLeft);
    assert.equal(normalTransform.ty, -computeOverviewSheetYTop(0, viewportHeight) || 0);

    assert.ok(sheets[0]);
    const stripLayout = computeStripLayout(sheets[0].komas, viewportWidth, gap);
    for (const item of stripLayout.items) {
      const overviewScreenX: number = item.x * normalTransform.scale + normalTransform.tx;
      const normalScreenX: number = item.x - scrollLeft;
      assert.equal(overviewScreenX, normalScreenX);
    }

    const overviewTarget = computeOverviewCameraTarget({
      inOverview: true,
      sheets,
      activeSheetIndex: 0,
      viewportWidth,
      viewportHeight,
      scrollLeft,
      gap,
      scale: DEFAULT_OVERVIEW_SCALE,
      panOffset: { x: 0, y: 0 },
    });
    assert.equal(overviewTarget.t, 1);
    assert.equal(overviewTarget.camScale, DEFAULT_OVERVIEW_SCALE);

    // Step through intermediate frames and verify monotonic progress before settling.
    let cam = { ...normalTarget };
    const intermediateTs: number[] = [];
    const intermediateScales: number[] = [];
    for (let i = 0; i < 60; i++) {
      const step = stepOverviewCamera(cam, overviewTarget, 1 / 60);
      cam = step.state;
      if (!step.settled) {
        intermediateTs.push(cam.t);
        intermediateScales.push(cam.camScale);
      } else {
        break;
      }
    }
    assert.ok(intermediateTs.length >= 5, "expected multiple intermediate frames");
    assert.ok(intermediateTs[0] !== undefined && intermediateScales[0] !== undefined);
    assert.ok(intermediateTs[0] > 0 && intermediateTs[0] < 1);
    assert.ok(
      intermediateScales[0] < 1.0 && intermediateScales[0] > DEFAULT_OVERVIEW_SCALE,
      "expected intermediate scale between 1.0 and target scale",
    );
    assert.equal(cam.t, 1);
    assert.equal(cam.camScale, DEFAULT_OVERVIEW_SCALE);

    // Zooming back in (e.g., on exit or resize) also produces intermediate frames and settles to 1.0.
    const exitStep = stepOverviewCamera(cam, normalTarget, 1 / 60);
    assert.equal(exitStep.settled, false);
    assert.ok(exitStep.state.t < 1 && exitStep.state.t > 0);
    assert.ok(exitStep.state.camScale > DEFAULT_OVERVIEW_SCALE && exitStep.state.camScale < 1.0);
  });

  void it("computes pointer-anchored zoom and cross-sheet drop targets", () => {
    const sheets = [
      makeSheet("sheet-1", [makeKoma("k1"), makeKoma("k2")]),
      makeSheet("sheet-2", [makeKoma("k3")]),
    ];
    const transform = { scale: 0.44, tx: 300, ty: 200 };
    const pointerX = 480;
    const pointerY = 260;
    const worldBefore = screenToWorld(pointerX, pointerY, transform);
    const zoomed = zoomOverviewAtPoint({
      nextScale: 0.6,
      pointerX,
      pointerY,
      lastTransform: transform,
      sheets,
      activeSheetIndex: 0,
      viewportWidth: 1200,
      viewportHeight: 760,
      gap: 10,
    });
    assert.equal(zoomed.scale, 0.6);

    const drop = computeOverviewDropTarget(
      worldBefore.x,
      computeOverviewSheetYTop(1, 760) + 100,
      sheets,
      1200,
      760,
      10,
    );
    assert.ok(drop);
    assert.equal(drop.sheetIndex, 1);
    assert.equal(drop.sheetId, "sheet-2");
  });

  void it("captures only visible komas and skips offscreen/unvisited komas", async () => {
    const sheet = makeSheet("sheet-1", [
      makeKoma("k1", "web", "fixed", 600),
      makeKoma("k2", "web", "fixed", 600),
      makeKoma("k3", "web", "fixed", 600),
    ]);
    const visibleIds = collectVisibleKomaIds(sheet, 1000, 0, 10);
    assert.deepEqual(visibleIds, ["k1", "k2"]);

    const captured: string[] = [];
    const coordinator = new OverviewCaptureCoordinator({
      isViewVisible: (id) => id === "k1" || id === "k2",
      captureView: async (id) => {
        captured.push(id);
        return `data:image/png;base64,${id}`;
      },
      setNativeViewsHidden: () => {},
    });

    const result = await coordinator.prepareOverview([k1, k2, k3], 1);
    assert.deepEqual(captured, ["k1", "k2"]);
    assert.equal(result.snapshots[k1]?.dataUrl, "data:image/png;base64,k1");
    assert.equal(result.snapshots[k2]?.dataUrl, "data:image/png;base64,k2");
    assert.equal(result.snapshots[k3], undefined);
  });

  void it("invalidates stale image cache on navigation, SPA update, and disposal (including in-flight capture)", async () => {
    let releaseCapture!: () => void;
    const gate = new Promise<void>((resolve) => {
      releaseCapture = resolve;
    });

    const coordinator = new OverviewCaptureCoordinator({
      isViewVisible: () => true,
      captureView: async (id) => {
        if (id === k1) {
          await gate;
        }
        return `data:image/png;base64,${id}`;
      },
      setNativeViewsHidden: () => {},
    });

    const inFlight = coordinator.prepareOverview([k1], 1);
    // Simulate SPA navigation while capturePage() is in flight.
    coordinator.invalidate(k1, "spa-navigation");
    releaseCapture();

    const res1 = await inFlight;
    assert.equal(res1.snapshots[k1]?.dataUrl, null);
    assert.ok(res1.invalidatedIds.includes(k1));
    assert.equal(coordinator.getCachedSnapshot(k1)?.dataUrl, null);

    // Subsequent capture succeeds, then full navigation and disposal clear it.
    const res2 = await coordinator.prepareOverview([k1], 2);
    assert.equal(res2.snapshots[k1]?.dataUrl, "data:image/png;base64,k1");

    coordinator.invalidate(k1, "navigation");
    assert.equal(coordinator.getCachedSnapshot(k1)?.dataUrl, null);

    coordinator.invalidate(k1, "disposed");
    assert.equal(coordinator.getCachedSnapshot(k1), undefined);
  });

  void it("survives capture failures and rapid toggle/cancel without leaving native views hidden", async () => {
    let hiddenState = false;
    const coordinator = new OverviewCaptureCoordinator({
      isViewVisible: () => true,
      captureView: async (id) => {
        if (id === k1) {
          throw new Error("capturePage failed");
        }
        return `data:image/png;base64,${id}`;
      },
      setNativeViewsHidden: (hidden) => {
        hiddenState = hidden;
      },
    });

    // Capture failure on k1 does not block k2.
    const prep = await coordinator.prepareOverview([k1, k2], 1);
    assert.equal(prep.snapshots[k1]?.dataUrl, null);
    assert.match(prep.snapshots[k1]?.error ?? "", /capturePage failed/);
    assert.equal(prep.snapshots[k2]?.dataUrl, "data:image/png;base64,k2");

    // Rapid toggle/cancel: seq 2 exits before seq 1's hide arrives.
    const exitRes = coordinator.setNativeHidden(false, 2);
    assert.equal(exitRes.hidden, false);
    assert.equal(hiddenState, false);

    const staleHideRes = coordinator.setNativeHidden(true, 1);
    assert.equal(staleHideRes.stale, true);
    assert.equal(staleHideRes.hidden, false);
    assert.equal(hiddenState, false);

    coordinator.setNativeHidden(true, 3);
    assert.equal(coordinator.setNativeHidden(false, 2).stale, true);
    assert.equal(hiddenState, true);
  });

  void it("preserves ViewLifecycleManager active/stowed state across overview hide/restore", () => {
    const visibilityLog: Array<{ id: string; visible: boolean }> = [];
    const closed: string[] = [];

    const views = new ViewLifecycleManager({
      partition: "persist:test",
      createView: (komaId): WebViewHandleLike => ({
        setBounds: () => {},
        setVisible: (visible) => {
          visibilityLog.push({ id: komaId, visible });
        },
        close: () => {
          closed.push(komaId);
        },
      }),
    });

    views.createView(k1, "https://example.com", { x: 0, y: 0, width: 600, height: 700 });
    views.createView(k2, "https://example.com/2");
    views.setPlacement(k2, "drawer");

    views.setOverviewHidden(true);
    // Exit updates live bounds before the final animation frame is presented.
    views.setPlacement(k1, "sheet", { bounds: { x: 0, y: 0, width: 710, height: 700 } });
    views.setOverviewHidden(false);

    assert.equal(closed.length, 0);
    assert.equal(views.getSnapshot(k1)?.visibility, "visible");
    assert.equal(views.getSnapshot(k2)?.state, "stowed");
    assert.deepEqual(
      visibilityLog.filter((e) => e.id === "k1").map((e) => e.visible),
      [true, false, false, true],
    );
  });

  void it("validates overview IPC payloads strictly", () => {
    const okPrep = validateIpcRequest("prepare-overview", [["k1", "k2"], 3]);
    assert.equal(okPrep.op, "prepare-overview");

    const okPrepRevs = validateIpcRequest("prepare-overview", [["k1"], 4, { k1: 0, k2: 2 }]);
    assert.equal(okPrepRevs.op, "prepare-overview");
    assert.deepEqual(okPrepRevs.knownRevisions, { k1: 0, k2: 2 });

    const okHide = validateIpcRequest("set-overview-native-hidden", [true, 3]);
    assert.equal(okHide.op, "set-overview-native-hidden");

    assert.throws(() => validateIpcRequest("prepare-overview", [["bad id!"], 1]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], -1]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, "bad"]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, { "bad id!": 0 }]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, { k1: -1 }]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, { k1: 1.5 }]));
    assert.throws(() => validateIpcRequest("set-overview-native-hidden", ["true", 1]));
  });

  void it("detects overview focus changes across komas and sheets and animates camera target", () => {
    const sheets = [
      makeSheet(
        "s1",
        [makeKoma("k1"), makeKoma("k2"), makeKoma("k3"), makeKoma("k4"), makeKoma("k5")],
        "k1",
      ),
      makeSheet("s2", [makeKoma("k6")], "k6"),
      makeSheet("s3", [makeKoma("k7")], "k7"),
      makeSheet("s4", [makeKoma("k8")], "k8"),
      makeSheet("s5", [makeKoma("k9")], "k9"),
    ];
    const prev = { sheets, activeSheetIndex: 0 };
    const sameFocus = { sheets, activeSheetIndex: 0 };
    assert.ok(sheets[0]);
    const nextKoma = {
      sheets: [{ ...sheets[0], focusedKomaId: KomaId("k5") }, ...sheets.slice(1)],
      activeSheetIndex: 0,
    };
    const nextSheet = { sheets, activeSheetIndex: 4 };

    assert.equal(didOverviewFocusMove(null, prev), false);
    assert.equal(didOverviewFocusMove(prev, sameFocus), false);
    assert.equal(didOverviewFocusMove(prev, nextKoma), true);
    assert.equal(didOverviewFocusMove(prev, nextSheet), true);

    const startTarget = computeOverviewCameraTarget({
      inOverview: true,
      sheets: prev.sheets,
      activeSheetIndex: prev.activeSheetIndex,
      viewportWidth: 1200,
      viewportHeight: 760,
      scrollLeft: 0,
      gap: 10,
      scale: DEFAULT_OVERVIEW_SCALE,
      panOffset: { x: 0, y: 0 },
    });
    const komaTarget = computeOverviewCameraTarget({
      inOverview: true,
      sheets: nextKoma.sheets,
      activeSheetIndex: nextKoma.activeSheetIndex,
      viewportWidth: 1200,
      viewportHeight: 760,
      scrollLeft: 0,
      gap: 10,
      scale: DEFAULT_OVERVIEW_SCALE,
      panOffset: { x: 0, y: 0 },
    });
    const sheetTarget = computeOverviewCameraTarget({
      inOverview: true,
      sheets: nextSheet.sheets,
      activeSheetIndex: nextSheet.activeSheetIndex,
      viewportWidth: 1200,
      viewportHeight: 760,
      scrollLeft: 0,
      gap: 10,
      scale: DEFAULT_OVERVIEW_SCALE,
      panOffset: { x: 0, y: 0 },
    });
    assert.ok(komaTarget.camX > startTarget.camX);
    assert.ok(sheetTarget.camY > startTarget.camY);

    let cam = { ...startTarget };
    for (let i = 0; i < 60; i++) {
      const step = stepOverviewCamera(cam, komaTarget, 1 / 60);
      cam = step.state;
      if (step.settled) break;
    }
    assert.equal(cam.camX, komaTarget.camX);
  });

  void it("pre-captures background snapshots, respects cooldown, and returns cached snapshots on overview entry", async () => {
    let now = 1_000;
    const captured: KomaId[] = [];
    let visible = new Set<KomaId>([k1]);
    const coordinator = new OverviewCaptureCoordinator({
      isViewVisible: (id) => visible.has(id),
      captureView: async (id) => {
        captured.push(id);
        return `data:image/png;base64,${id}-${String(now)}`;
      },
      setNativeViewsHidden: () => {},
      now: () => now,
      cooldownMs: 30_000,
    });

    // Capture sheet 1's visible koma before switching away.
    coordinator.captureBackground([k1]);
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(captured, [k1]);

    // Within cooldown, background recapture is skipped.
    now = 10_000;
    coordinator.captureBackground([k1]);
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(captured, [k1]);

    // Switch to sheet 2: k1 is no longer visible, but its cached snapshot is returned.
    visible = new Set<KomaId>([k2]);
    const res1 = await coordinator.prepareOverview([k2], 1);
    assert.deepEqual(captured, [k1, k2]);
    assert.equal(res1.snapshots[k1]?.dataUrl, "data:image/png;base64,k1-1000");
    assert.equal(res1.snapshots[k2]?.dataUrl, "data:image/png;base64,k2-10000");

    // Re-entering overview within cooldown skips recapturing k2.
    now = 20_000;
    const res2 = await coordinator.prepareOverview([k2], 2);
    assert.deepEqual(captured, [k1, k2]);
    assert.equal(res2.snapshots[k2]?.dataUrl, "data:image/png;base64,k2-10000");

    // After cooldown expires, k2 is recaptured.
    now = 45_000;
    const res3 = await coordinator.prepareOverview([k2], 3);
    assert.deepEqual(captured, [k1, k2, k2]);
    assert.equal(res3.snapshots[k2]?.dataUrl, "data:image/png;base64,k2-45000");

    // Invalidation bypasses cooldown immediately.
    coordinator.invalidate(k2, "navigation");
    const res4 = await coordinator.prepareOverview([k2], 4);
    assert.deepEqual(captured, [k1, k2, k2, k2]);
    assert.ok(res4.invalidatedIds.includes(k2));
    assert.equal(res4.snapshots[k2]?.dataUrl, "data:image/png;base64,k2-45000");
  });

  void it("discards a first background capture pruned before it finishes", async () => {
    const saved: KomaId[] = [];
    const coordinator = new OverviewCaptureCoordinator({
      isViewVisible: () => true,
      captureView: async () => "data:image/jpeg;base64,YQ==",
      setNativeViewsHidden: () => {},
      diskCache: {
        load: () => new Map(),
        save: async (id) => {
          saved.push(id);
        },
        remove: async () => {},
        clear: async () => {},
      },
    });

    coordinator.captureBackground([closedId, liveId]);
    coordinator.prune(new Set([liveId]));
    await Promise.resolve();
    assert.equal(coordinator.getCachedSnapshot(closedId), undefined);
    assert.deepEqual(saved, [liveId]);
  });

  void it("restores only the last requested thumbnail after overlapping saves and removals", async () => {
    const dir = mkdtempSync(join(tmpdir(), "koma-overview-cache-"));
    const old = "data:image/jpeg;base64,YQ==";
    const fresh = "data:image/jpeg;base64,Yg==";
    try {
      const store = createOverviewDiskCache(dir);
      await Promise.all([
        store.save(closedId, old),
        store.remove(closedId),
        store.save(liveId, old),
        store.remove(liveId),
        store.save(liveId, fresh),
      ]);
      const restored = createOverviewDiskCache(dir).load(new Set([closedId, liveId]));
      assert.deepEqual(restored, new Map([[liveId, fresh]]));
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  void it("persists snapshots to disk, restores on restart without cooldown, prunes orphans, and clears when opted out", async () => {
    const tempDir = mkdtempSync(join(tmpdir(), "koma-overview-cache-"));
    const cacheDir = join(tempDir, "thumbnails");
    const jpegA = `data:image/jpeg;base64,${Buffer.from("jpeg-a").toString("base64")}`;
    const jpegB = `data:image/jpeg;base64,${Buffer.from("jpeg-b").toString("base64")}`;
    const jpegFresh = `data:image/jpeg;base64,${Buffer.from("jpeg-fresh").toString("base64")}`;

    try {
      const store1 = createOverviewDiskCache(cacheDir);
      await store1.save(k1, jpegA);
      await store1.save(k2, jpegB);
      await store1.save(KomaId("orphan"), jpegA);
      await store1.save(KomaId("../escape"), jpegA);
      writeFileSync(join(cacheDir, ".stale.tmp"), "partial");

      assert.equal(existsSync(join(cacheDir, "k1.jpg")), true);
      assert.equal(existsSync(join(cacheDir, "k2.jpg")), true);
      assert.equal(existsSync(join(cacheDir, "orphan.jpg")), true);

      // Restart with a fresh coordinator: k1 and k2 exist, orphan is pruned.
      const captured: KomaId[] = [];
      const store2 = createOverviewDiskCache(cacheDir);
      const removals: Promise<void>[] = [];
      const coordinator = new OverviewCaptureCoordinator({
        isViewVisible: (id) => id === k1,
        captureView: async (id) => {
          captured.push(id);
          return jpegFresh;
        },
        setNativeViewsHidden: () => {},
        diskCache: {
          ...store2,
          remove(id) {
            const removal = store2.remove(id);
            removals.push(removal);
            return removal;
          },
        },
        diskCacheEnabled: true,
      });

      coordinator.restoreFromDisk(new Set([k1, k2]));
      assert.equal(existsSync(join(cacheDir, "orphan.jpg")), false);
      assert.equal(existsSync(join(cacheDir, ".stale.tmp")), false);

      // Restored k2 (offscreen/other sheet) is returned from disk; visible k1 recaptures fresh.
      const res = await coordinator.prepareOverview([k1], 1);
      assert.deepEqual(captured, [k1]);
      assert.equal(res.snapshots[k1]?.dataUrl, jpegFresh);
      assert.equal(res.snapshots[k2]?.dataUrl, jpegB);

      // Pruning removes closed komas (e.g. terminals or deferred webs) from memory and disk.
      coordinator.prune(new Set([k1]));
      await Promise.all(removals);
      assert.equal(coordinator.getCachedSnapshot(k2), undefined);
      assert.equal(existsSync(join(cacheDir, "k2.jpg")), false);

      // Opting out clears the entire disk cache directory and skips subsequent writes.
      const saving = store2.save(k1, jpegFresh);
      await Promise.all([saving, coordinator.setDiskCacheEnabled(false)]);
      assert.equal(existsSync(cacheDir), false);
    } finally {
      rmSync(tempDir, { recursive: true, force: true });
    }
  });

  void it("omits unchanged cached snapshots when knownRevisions matches and resyncs when empty or invalidated", async () => {
    let clock = 1_000;
    const coordinator = new OverviewCaptureCoordinator({
      isViewVisible: (id) => id === k1 || id === k2,
      captureView: async (id) => `data:image/jpeg;base64,${id}-${String(clock)}`,
      setNativeViewsHidden: () => {},
      now: () => clock,
      cooldownMs: 30_000,
    });

    const first = await coordinator.prepareOverview([k1, k2], 1);
    assert.equal(first.snapshots[k1]?.revision, 0);
    assert.equal(first.snapshots[k2]?.revision, 0);

    // Re-entry with matching revisions omits both unchanged snapshots.
    const known: OverviewRevisions = {
      [k1]: first.snapshots[k1].revision,
      [k2]: first.snapshots[k2].revision,
    };
    const unchanged = await coordinator.prepareOverview([k1, k2], 2, known);
    assert.deepEqual(Object.keys(unchanged.snapshots), []);
    assert.deepEqual(unchanged.invalidatedIds, []);

    // Recreated renderer (empty knownRevisions) receives the full snapshot set again.
    const resync = await coordinator.prepareOverview([], 3, {});
    assert.equal(resync.snapshots[k1]?.dataUrl, first.snapshots[k1]?.dataUrl);
    assert.equal(resync.snapshots[k2]?.dataUrl, first.snapshots[k2]?.dataUrl);

    // Invalidating k1 emits invalidatedIds and forces a fresh snapshot on recapture.
    clock += 1_000;
    coordinator.invalidate(k1, "navigation");
    const afterInvalidate = await coordinator.prepareOverview([k1], 4, known);
    assert.ok(afterInvalidate.invalidatedIds.includes(k1));
    assert.equal(afterInvalidate.snapshots[k1]?.revision, 1);
    assert.equal(afterInvalidate.snapshots[k1]?.dataUrl, "data:image/jpeg;base64,k1-2000");
    assert.equal(afterInvalidate.snapshots[k2], undefined);

    // Disposing k2 reports invalidation even when knownRevisions still holds its old revision.
    coordinator.invalidate(k2, "disposed");
    const afterDispose = await coordinator.prepareOverview([], 5, {
      [k1]: afterInvalidate.snapshots[k1].revision,
      [k2]: first.snapshots[k2].revision,
    });
    assert.ok(afterDispose.invalidatedIds.includes(k2));
    assert.deepEqual(Object.keys(afterDispose.snapshots), []);
  });
});
