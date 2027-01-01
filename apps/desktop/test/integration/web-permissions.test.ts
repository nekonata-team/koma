import { describe, it } from "node:test";
import { runElectronTest } from "./run-electron-test.js";

if (process.argv.includes("--foreground-vimium")) {
  runElectronTest("web-permissions", 45_000, "--foreground-vimium");
} else {
  void describe("WebKoma permissions, notifications, and API Electron integration", () => {
    void it("verifies permissions, Profile/Private isolation, notifications, auth, transfer, and bridge injection without a visible window", () => {
      runElectronTest("web-permissions", 45_000);
    });
  });
}
