import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { describe, it } from "node:test";

const electronBin: unknown = require("electron");
assert.ok(typeof electronBin === "string", "Electron must export an executable path");

void describe("WebKoma permissions, notifications, and API Electron integration", () => {
  void it("verifies permissions, Profile/Private isolation, notifications, auth, transfer, and bridge injection without a visible window", () => {
    const runnerPath = join(__dirname, "electron-web-permissions-runner.js");
    execFileSync(electronBin, [runnerPath], {
      stdio: "pipe",
      timeout: 45_000,
    });
    assert.ok(true);
  });
});
