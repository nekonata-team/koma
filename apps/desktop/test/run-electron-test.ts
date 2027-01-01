import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempDisposableSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export function runElectronTest(runner: string, timeout: number, ...args: string[]): void {
  const electronBin: unknown = require("electron");
  assert.ok(typeof electronBin === "string", "Electron must export an executable path");

  // Chromium can still write userData until the Electron process exits.
  using root = mkdtempDisposableSync(join(tmpdir(), `koma-${runner}-`));
  execFileSync(electronBin, [join(__dirname, `electron-${runner}-runner.js`), ...args], {
    env: { ...process.env, KOMA_TEST_ROOT: root.path },
    stdio: "pipe",
    timeout,
  });
}
