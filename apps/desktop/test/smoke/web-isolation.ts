import { waitUntil } from "../helpers/wait-until.js";
import { loadNativeBridge } from "../../src/platform/native.js";
import { resolveWebUrl } from "../../src/features/workspace/host-actions.main.js";
import { isObjectRecord } from "../../src/shared/record.js";
import assert from "node:assert/strict";
import type { WebKomaRegistry } from "../../src/features/web/web-koma-registry.main.js";
import { KomaId } from "../../src/platform/contract.js";

export async function runSmokeViewIsolationCheck(webRegistry: WebKomaRegistry): Promise<void> {
  const native = loadNativeBridge();
  const resolve = (input: string) => resolveWebUrl(input, native, "brave");
  for (const [input, expected] of [
    ["localhost:3000/app", "http://localhost:3000/app"],
    ["127.0.0.1:5173", "http://127.0.0.1:5173"],
    ["example.test:8080", "http://example.test:8080"],
    ["[::1]:8080/path", "http://[::1]:8080/path"],
    [String.raw`C:\Temp\a.html`, "file:///C:/Temp/a.html"],
    ["app://callback?code=test", "app://callback?code=test"],
    ["org.example.app:/callback?code=test", "org.example.app:/callback?code=test"],
  ] as const) {
    assert.equal(resolve(input), expected, input);
  }
  for (const query of ["two words", "site:example.org test", "site:example.org"]) {
    const search = new URL(resolve(query));
    assert.equal(search.hostname, "search.brave.com", query);
    assert.equal(search.searchParams.get("q"), query);
  }
  const { views, webManager } = webRegistry;
  const smokeWeb1 = KomaId("smoke-web-1");
  views.createView(smokeWeb1, "about:blank", { x: 0, y: 0, width: 320, height: 240 });
  const rawView = webRegistry.getRawView(smokeWeb1);
  if (!rawView) {
    throw new Error("Smoke check failed: WebContentsView was not created");
  }
  await rawView.webContents.loadURL("about:blank");
  const leaked: unknown = await rawView.webContents.executeJavaScript(
    "({ hasKomaDesktop: typeof window.komaDesktop !== 'undefined', " +
      "hasProcess: typeof process !== 'undefined', " +
      "hasRequire: typeof require !== 'undefined' })",
  );
  if (
    !isObjectRecord(leaked) ||
    leaked.hasKomaDesktop !== false ||
    leaked.hasProcess !== false ||
    leaked.hasRequire !== false
  ) {
    throw new Error(
      `Smoke check failed: isolated web view leaked globals: ${JSON.stringify(leaked)}`,
    );
  }
  const webdriver: unknown = await rawView.webContents.executeJavaScript("navigator.webdriver");
  if (webdriver !== false) {
    throw new Error(
      `Smoke check failed: expected navigator.webdriver=false, got ${String(webdriver)}`,
    );
  }

  const wc = rawView.webContents;
  wc.debugger.attach();
  try {
    await wc.debugger.sendCommand("Emulation.setPageScaleFactor", { pageScaleFactor: 2 });
    const scale = () => wc.executeJavaScript("visualViewport.scale");
    await waitUntil(async () => (await scale()) > 1, 2000, "pinch zoom enabled");
    webManager.resetZoom(smokeWeb1);
    await waitUntil(async () => (await scale()) === 1, 2000, "reset pinch zoom");
  } finally {
    wc.debugger.detach();
  }

  const stowed = views.setPlacement(smokeWeb1, "drawer");
  if (!stowed || stowed.state !== "stowed" || stowed.disposed) {
    throw new Error("Smoke check failed: drawer stow did not preserve view");
  }
  const restored = views.setPlacement(smokeWeb1, "sheet", {
    bounds: { x: 0, y: 0, width: 320, height: 240 },
  });
  if (!restored || restored.state !== "active" || restored.visibility !== "visible") {
    throw new Error("Smoke check failed: sheet restore did not reactivate view");
  }
  if (!views.closeView(smokeWeb1) || views.closeView(smokeWeb1)) {
    throw new Error("Smoke check failed: closeView did not enforce single-release");
  }
  if (webRegistry.hasRawView(smokeWeb1) || webManager.getState(smokeWeb1)) {
    throw new Error("Smoke check failed: closed Web Koma still registered");
  }
}
