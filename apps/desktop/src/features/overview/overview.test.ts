import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { OverviewCaptureCoordinator } from "./capture-coordinator.main.js";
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
} from "./overview.ui.js";
import { computeStripLayout } from "../sheet/layout.shared.js";
import {
  KomaId,
  SheetId,
  type DesktopKomaSnapshot,
  type DesktopSheetSnapshot,
} from "../../platform/contract.js";

const k1 = KomaId("k1");
const k2 = KomaId("k2");
const k3 = KomaId("k3");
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

void describe("Overview camera and layout", () => {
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
});
