import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { describe, it } from "node:test";

const electronBin: unknown = require("electron");
assert.ok(typeof electronBin === "string", "Electron must export an executable path");

void describe("WebKoma Electron integration", () => {
  void it("verifies navigation, subframe isolation, POST body, about:blank opener, independent zoom, error retry, and OOPIF input", () => {
    const runnerPath = join(__dirname, "electron-web-runner.js");
    execFileSync(electronBin, [runnerPath], {
      stdio: "pipe",
      timeout: 30_000,
    });
    assert.ok(true);
  });
});
