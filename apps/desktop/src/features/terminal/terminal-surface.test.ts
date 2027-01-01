import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { resolveTerminalImeRect, resolveTerminalTypography } from "./terminal-surface.ui.js";

void describe("Terminal surface layout", () => {
  void it("places the IME textarea at cursor coordinates and clamps within canvas bounds", () => {
    const rect = resolveTerminalImeRect(
      { left: 120, top: 40, width: 400, height: 240 },
      8,
      { cellH: 20 },
      { col: 10, row: 5 },
    );
    assert.deepEqual(rect, { left: 204, top: 144, width: 400, height: 20 });

    const clamped = resolveTerminalImeRect(
      { left: 10, top: 20, width: 100, height: 60 },
      8,
      { cellH: 20 },
      { col: 99, row: 99 },
    );
    assert.deepEqual(clamped, { left: 98, top: 56, width: 100, height: 20 });
  });

  void it("resolves Ghostty font family, size, and cell height adjustments for Canvas 2D", () => {
    const custom = resolveTerminalTypography(
      {
        terminalFontFamily: ["JetBrains Mono", 'My "Quoted" Font'],
        terminalFontFamilyBold: ["JetBrains Mono Bold"],
        terminalBoldWeight: 650,
        terminalFontSize: 16,
        terminalCellHeightScale: 1.25,
        terminalCellHeightPixels: 2,
        terminalLigatures: false,
      },
      { ascent: 14, descent: 6 },
    );
    assert.equal(
      custom.font,
      '16px "JetBrains Mono", "My \\"Quoted\\" Font", Menlo, Consolas, "DejaVu Sans Mono", monospace',
    );
    assert.equal(
      custom.boldFont,
      '650 16px "JetBrains Mono Bold", "JetBrains Mono", "My \\"Quoted\\" Font", Menlo, Consolas, "DejaVu Sans Mono", monospace',
    );
    assert.equal(custom.ligatures, false);
    assert.equal(custom.cellH, 27);
    assert.equal(custom.baseline, 18);
  });
});
