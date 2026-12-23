import assert from "node:assert/strict";
import { it } from "node:test";
import { setDefaultBrowser, showDefaultBrowser } from "../src/features/web/default-browser.main.js";

function browserApp() {
  const handled = new Set<string>();
  const requests: string[] = [];
  return {
    isPackaged: true,
    handled,
    requests,
    getApplicationNameForProtocol: (url: string) =>
      handled.has(new URL(url).protocol.slice(0, -1)) ? "Koma.app" : "Other",
    isDefaultProtocolClient: (scheme: string) => handled.has(scheme),
    setAsDefaultProtocolClient(scheme: string) {
      requests.push(scheme);
      handled.add(scheme);
      return true;
    },
  };
}

void it("reports different HTTP and HTTPS defaults and requests only the missing scheme", () => {
  const app = browserApp();
  app.handled.add("https");
  assert.equal(showDefaultBrowser(app), "Default browsers: HTTP: Other, HTTPS: Koma");
  setDefaultBrowser(app);
  assert.deepEqual(app.requests, ["http"]);
  assert.equal(showDefaultBrowser(app), "Default browser: Koma");
});

void it("never registers the Electron development host", () => {
  const app = browserApp();
  app.isPackaged = false;
  assert.match(setDefaultBrowser(app), /Koma\.app/);
  assert.deepEqual(app.requests, []);
});

void it("does not ask twice when macOS updates both handlers at once", () => {
  const app = browserApp();
  app.setAsDefaultProtocolClient = (scheme) => {
    app.requests.push(scheme);
    app.handled.add("https");
    app.handled.add("http");
    return true;
  };
  setDefaultBrowser(app);
  assert.deepEqual(app.requests, ["https"]);
});

void it("does not report success when the system has not applied the change", () => {
  const app = browserApp();
  app.setAsDefaultProtocolClient = () => true;
  assert.match(setDefaultBrowser(app), /Confirm/);
  app.setAsDefaultProtocolClient = () => false;
  assert.match(setDefaultBrowser(app), /not completed/);
});
