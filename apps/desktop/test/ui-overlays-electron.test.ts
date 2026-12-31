import assert from "node:assert/strict";
import { createTestShell } from "./test-shell.js";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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

  for (const mode of ["regular", "private"]) {
    void it(`confirms repeated quit and close before tearing down a ${mode} workspace`, () => {
      const dir = mkdtempSync(join(tmpdir(), "koma-quit-"));
      try {
        writeFileSync(join(dir, "dirty.html"), "<input>");
        const output = execFileSync(
          electronBin,
          [
            join(__dirname, "electron-quit-runner.js"),
            ...(mode === "private" ? ["--private"] : []),
          ],
          {
            env: {
              ...process.env,
              KOMA_STATE_DIR: dir,
              KOMA_CONFIG: join(dir, "config.toml"),
              KOMA_SOCKET: undefined,
              KOMA_PROFILE_ID: undefined,
              KOMA_PRIVATE: undefined,
              KOMA_HEADLESS: "1",
              SHELL: createTestShell(dir),
            },
            encoding: "utf8",
            timeout: 25_000,
            killSignal: "SIGKILL",
          },
        );
        assert.match(output, /confirmed Leave/);
      } finally {
        rmSync(dir, { recursive: true, force: true });
      }
    });
  }
});
