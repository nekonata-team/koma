import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { describe, it } from "node:test";

const electronBin: unknown = require("electron");
assert.ok(typeof electronBin === "string", "Electron must export an executable path");

void describe("Palette, Drawer, Notifications, Status, and IME Electron integration", () => {
  void it("verifies real Renderer -> Preload -> IPC -> N-API -> PTY integration across Palette, IME, Esc restore, Drawer, Notifications, and Status", () => {
    const runnerPath = join(__dirname, "electron-overlays-runner.js");
    execFileSync(electronBin, [runnerPath], {
      stdio: "pipe",
      timeout: 30_000,
    });
    assert.ok(true);
  });
});
