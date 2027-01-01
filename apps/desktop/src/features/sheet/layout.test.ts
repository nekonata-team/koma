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
} from "./layout.shared.js";
import { KomaId, MAX_KOMA_WIDTH } from "../../platform/contract.js";
import { makeKoma } from "../../../test/helpers/sheet.js";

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
