import { describe, it } from "node:test";
import { runElectronTest } from "./run-electron-test.js";

void describe("WebKoma Electron integration", () => {
  void it("verifies navigation, subframe isolation, POST body, about:blank opener, independent zoom, error retry, and OOPIF input", () => {
    runElectronTest("web", 30_000);
  });
});
