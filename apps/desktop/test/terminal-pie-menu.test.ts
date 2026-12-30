import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  TerminalPieMenuController,
  buildTerminalPieMenuNodes,
  type TerminalPieMenuActions,
} from "../src/features/pie-menu/terminal-pie-menu.main.js";
import type { PieMenuOverlayHost } from "../src/features/pie-menu/web-pie-menu.main.js";
import { KomaId, type PieMenuOpenPayload } from "../src/shared/contract.js";

void describe("terminal pie menu", () => {
  void it("builds nodes dynamically from selection and link context", () => {
    const plain = buildTerminalPieMenuNodes({ hasSelection: false, hasLink: false });
    assert.deepEqual(
      plain.map((n) => n.key),
      ["term:paste", "term:clear", "group:koma"],
    );

    const full = buildTerminalPieMenuNodes({ hasSelection: true, hasLink: true });
    assert.deepEqual(
      full.map((n) => n.key),
      [
        "term:open_link",
        "term:copy_link",
        "term:copy",
        "term:search",
        "term:paste",
        "term:clear",
        "group:koma",
      ],
    );
  });

  void it("executes picked commands and restores focus on cancel", async () => {
    const shown: PieMenuOpenPayload[] = [];
    let hides = 0;
    const overlay: PieMenuOverlayHost = {
      show(payload) {
        shown.push(payload);
      },
      hide() {
        hides += 1;
      },
      dispose() {},
    };

    const calls: string[] = [];
    const actions: TerminalPieMenuActions = {
      writeClipboard: (text) => calls.push(`clip:write:${text}`),
      readClipboard: () => "pasted-text",
      pasteTerminal: (id, text) => calls.push(`paste:${id}:${text}`),
      clearTerminal: (id) => calls.push(`clear:${id}`),
      openExternalUrl: (url) => calls.push(`open:${url}`),
      searchSelection: (id, text) => calls.push(`search:${id}:${text}`),
      focusKoma: (id) => calls.push(`focus-koma:${id}`),
      focusTerminalSurface: () => calls.push("focus-surface"),
      closeKoma: (id) => calls.push(`close:${id}`),
      duplicateKoma: (id) => calls.push(`dup:${id}`),
      getWindowBounds: () => ({ x: 0, y: 0, width: 1200, height: 800 }),
    };

    const term1 = KomaId("term-1");
    const controller = new TerminalPieMenuController(overlay, actions);

    const req1 = controller.handleContextMenu(
      {
        komaId: term1,
        clientX: 100,
        clientY: 200,
        selectedText: "rust error",
        linkUrl: "https://example.com",
      },
      { x: 10, y: 20 },
    );
    assert.equal(shown[0]?.anchorX, 110);
    assert.equal(shown[0]?.anchorY, 220);
    assert.equal(controller.pick(req1, "term:search"), true);
    assert.deepEqual(calls, ["focus-koma:term-1", "search:term-1:rust error"]);
    assert.equal(hides, 1);

    calls.length = 0;
    const req2 = controller.handleContextMenu({
      komaId: term1,
      clientX: 50,
      clientY: 60,
      selectedText: null,
      linkUrl: null,
    });
    assert.equal(controller.pick(req2, "term:paste"), true);
    await Promise.resolve();
    assert.deepEqual(calls, ["focus-koma:term-1", "focus-surface", "paste:term-1:pasted-text"]);

    calls.length = 0;
    const req3 = controller.handleContextMenu({
      komaId: term1,
      clientX: 50,
      clientY: 60,
      selectedText: null,
      linkUrl: null,
    });
    assert.equal(controller.pick(req3, "group:koma/koma:duplicate"), true);
    assert.deepEqual(calls, ["focus-koma:term-1", "dup:term-1"]);

    calls.length = 0;
    const req4 = controller.handleContextMenu({
      komaId: term1,
      clientX: 50,
      clientY: 60,
      selectedText: null,
      linkUrl: null,
    });
    assert.equal(controller.cancel(req4, "escape"), true);
    assert.deepEqual(calls, ["focus-koma:term-1", "focus-surface"]);
  });
});
