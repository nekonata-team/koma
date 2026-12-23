import type { App } from "electron";

type BrowserApp = Pick<
  App,
  | "isPackaged"
  | "getApplicationNameForProtocol"
  | "isDefaultProtocolClient"
  | "setAsDefaultProtocolClient"
>;

export function showDefaultBrowser(app: BrowserApp): string {
  const name = (scheme: string) =>
    app.getApplicationNameForProtocol(`${scheme}://example.com/`).replace(/\.app$/i, "") || "None";
  const http = name("http");
  const https = name("https");
  return http === https
    ? `Default browser: ${https}`
    : `Default browsers: HTTP: ${http}, HTTPS: ${https}`;
}

export function setDefaultBrowser(app: BrowserApp): string {
  if (!app.isPackaged) return "Open Koma.app to set it as the default browser";
  // macOS can change both handlers after the first request.
  for (const scheme of ["https", "http"]) {
    if (app.isDefaultProtocolClient(scheme)) continue;
    if (!app.setAsDefaultProtocolClient(scheme)) {
      return `Change not completed. ${showDefaultBrowser(app)}`;
    }
    if (!app.isDefaultProtocolClient(scheme)) {
      return "Confirm the change in macOS, then check Show default browser";
    }
  }
  return "Koma is the default browser";
}
