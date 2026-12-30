import { isObjectRecord } from "../../shared/record.js";
import { writeFileSync, mkdirSync } from "node:fs";
import { delimiter, dirname } from "node:path";
import type { WebContentsView } from "electron";
import { bundledCliDir } from "../../platform/paths.js";
import type {
  DesktopIpcReply,
  DesktopTerminalLaunch,
  DesktopTerminalIpcRequest,
  DesktopWebIpcRequest,
  KomaId,
  NativeDesktopBridge,
  NativeTerminalBridge,
  SurfaceBounds,
} from "../../shared/contract.js";
import type { ViewLifecycleManager } from "../workspace/lifecycle.main.js";
import type { TerminalManager } from "../terminal/terminal-manager.main.js";
import { isSupportedNavigationScheme, type WebKomaManager } from "../web/web-koma-manager.main.js";
import type { WebBridgeManager } from "../web/web-bridges.main.js";

interface PendingLoadWait {
  requestId: number;
  komaId: string;
  cancel: (reason: string) => void;
}

export interface DesktopIpcRuntimeDeps {
  sessionId: string;
  profileId?: string | undefined;
  socketPath: string;
  native: NativeDesktopBridge;
  terminalNative?: NativeTerminalBridge | null | undefined;
  views: ViewLifecycleManager;
  rawWebViews: Map<KomaId, WebContentsView>;
  prepareDeferredWeb: (komaId: KomaId) => string | undefined;
  webManager: WebKomaManager;
  webBridges?: WebBridgeManager | null | undefined;
  terminals?: TerminalManager | null | undefined;
  getDefaultBounds: () => SurfaceBounds;
  syncWorkspace: () => void;
  captureTerminalPng?: ((komaId: KomaId) => Promise<Buffer | null>) | undefined;
  remoteDebuggingPort?: () => number | null;
  openDevToolsKoma?: ((komaId: KomaId) => KomaId | null) | undefined;
}

export class DesktopIpcRuntime {
  private readonly deps: DesktopIpcRuntimeDeps;
  private readonly restoring = new WeakMap<WebContentsView, Promise<void>>();
  private readonly pendingLoads = new Map<string, PendingLoadWait>();
  private readonly refFrameMap = new Map<string, Map<string, number>>();
  private disposed = false;

  constructor(deps: DesktopIpcRuntimeDeps) {
    this.deps = deps;
  }

  restoreTerminals(restored: readonly DesktopTerminalLaunch[]): void {
    for (const { komaId, cwd, command } of restored) {
      try {
        this.spawnTerminal(komaId, cwd, command);
      } catch (err) {
        console.warn(`[koma:startup] Could not restore terminal ${komaId}:`, err);
      }
    }
  }

  launchTerminal({ komaId, cwd, command }: DesktopTerminalLaunch): void {
    if (!this.deps.terminals?.getSnapshot(komaId)) this.spawnTerminal(komaId, cwd, command);
  }

  private spawnTerminal(komaId: KomaId, cwd?: string, command?: string): void {
    const { terminals, profileId, socketPath } = this.deps;
    if (!terminals) throw new Error("Terminal runtime unavailable");
    const cliDir = bundledCliDir();
    const currentPath = process.env.PATH ?? "";
    const extraEnv =
      cliDir && !currentPath.split(delimiter).includes(cliDir)
        ? [{ key: "PATH", value: currentPath ? `${cliDir}${delimiter}${currentPath}` : cliDir }]
        : undefined;
    terminals.spawnTerminal({
      komaId,
      cols: 80,
      rows: 24,
      cellPxW: 8,
      cellPxH: 16,
      bounds: this.deps.getDefaultBounds(),
      cwd,
      command,
      profileId,
      socketPath,
      extraEnv,
    });
  }

  handleTerminalRequests(requests: DesktopTerminalIpcRequest[]): void {
    for (const req of requests) {
      if (this.disposed) {
        this.reply({
          requestId: req.requestId,
          ok: false,
          error: "Desktop session is shutting down",
        });
        continue;
      }
      this.handleTerminalRequest(req);
    }
  }

  handleWebRequests(requests: DesktopWebIpcRequest[]): void {
    for (const req of requests) {
      if (this.disposed) {
        this.reply({
          requestId: req.requestId,
          ok: false,
          error: "Desktop session is shutting down",
        });
        continue;
      }
      void this.handleWebRequest(req).catch((err: unknown) => {
        this.reply({
          requestId: req.requestId,
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        });
      });
    }
  }

  cancelForKoma(komaId: string, reason: string): void {
    this.refFrameMap.delete(komaId);
    const pending = this.pendingLoads.get(komaId);
    if (pending) {
      this.pendingLoads.delete(komaId);
      pending.cancel(reason);
    }
  }

  dispose(): void {
    if (this.disposed) {
      return;
    }
    for (const [komaId, pending] of this.pendingLoads) {
      this.pendingLoads.delete(komaId);
      pending.cancel("Desktop session is shutting down");
    }
    this.disposed = true;
    this.refFrameMap.clear();
  }

  private reply(reply: DesktopIpcReply): void {
    if (this.disposed) return;
    try {
      this.deps.native.resolveDesktopIpcRequest(this.deps.sessionId, reply);
    } catch {
      // Session may already be shut down.
    }
  }

  private handleTerminalRequest(req: DesktopTerminalIpcRequest): void {
    const terminals = this.deps.terminals;
    const termNative = this.deps.terminalNative;

    try {
      switch (req.op) {
        case "place":
        case "new": {
          if (req.op === "place") {
            this.launchTerminal({ komaId: req.komaId, cwd: req.cwd, command: req.text });
          } else {
            this.spawnTerminal(req.komaId, req.cwd);
            if (req.text) {
              const ok = termNative?.terminalRunCommand?.(req.komaId, req.text);
              if (!ok) {
                throw new Error(`Terminal did not accept command input: ${req.komaId}`);
              }
            }
          }
          this.deps.syncWorkspace();
          this.reply({ requestId: req.requestId, ok: true });
          return;
        }
        case "text": {
          if (!termNative?.terminalSnapshotText) {
            throw new Error("Terminal snapshot unavailable");
          }
          const text = termNative.terminalSnapshotText(req.komaId, req.lines ?? undefined);
          this.reply({ requestId: req.requestId, ok: true, value: text });
          return;
        }
        case "send": {
          if (!terminals) {
            throw new Error("Terminal runtime unavailable");
          }
          const sent = terminals.writeInput(req.komaId, req.text ?? "");
          if (!sent) {
            throw new Error(`Terminal not ready: ${req.komaId}`);
          }
          this.reply({ requestId: req.requestId, ok: true });
          return;
        }
        case "run": {
          if (!termNative?.terminalRunCommand) {
            throw new Error("Terminal run command unavailable");
          }
          const ok = termNative.terminalRunCommand(req.komaId, req.text ?? "");
          if (!ok) {
            throw new Error(`Terminal did not accept command input: ${req.komaId}`);
          }
          this.reply({ requestId: req.requestId, ok: true });
          return;
        }
        case "press": {
          if (!termNative?.terminalPressChord) {
            throw new Error("Terminal press chord unavailable");
          }
          const ok = termNative.terminalPressChord(req.komaId, req.text ?? "");
          if (!ok) {
            throw new Error(`Terminal session ended: ${req.komaId}`);
          }
          this.reply({ requestId: req.requestId, ok: true });
          return;
        }
        case "kill": {
          if (!termNative?.terminalSignalForeground) {
            throw new Error("Terminal signal unavailable");
          }
          const ok = termNative.terminalSignalForeground(req.komaId, req.text ?? "");
          if (!ok) {
            throw new Error(`Terminal did not accept signal: ${req.komaId}`);
          }
          this.reply({ requestId: req.requestId, ok: true });
          return;
        }
        case "screenshot": {
          const dest = req.path;
          if (!dest) {
            throw new Error("Screenshot path missing");
          }
          const capture = this.deps.captureTerminalPng;
          if (capture) {
            void capture(req.komaId)
              .then((png) => {
                const buf =
                  png ??
                  (termNative?.terminalScreenshotPng
                    ? Buffer.from(termNative.terminalScreenshotPng(req.komaId), "base64")
                    : null);
                if (!buf) {
                  throw new Error("Terminal screenshot unavailable");
                }
                mkdirSync(dirname(dest), { recursive: true });
                writeFileSync(dest, buf);
                return this.reply({ requestId: req.requestId, ok: true, value: dest });
              })
              .catch((err: unknown) => {
                this.reply({
                  requestId: req.requestId,
                  ok: false,
                  error: err instanceof Error ? err.message : String(err),
                });
              });
            return;
          }
          if (!termNative?.terminalScreenshotPng) {
            throw new Error("Terminal screenshot unavailable");
          }
          const base64 = termNative.terminalScreenshotPng(req.komaId);
          mkdirSync(dirname(dest), { recursive: true });
          writeFileSync(dest, Buffer.from(base64, "base64"));
          this.reply({ requestId: req.requestId, ok: true, value: dest });
          return;
        }
        case "screenshot-png": {
          const capture = this.deps.captureTerminalPng;
          if (capture) {
            void capture(req.komaId)
              .then((png) => {
                const base64 = png
                  ? png.toString("base64")
                  : termNative?.terminalScreenshotPng?.(req.komaId);
                if (!base64) {
                  throw new Error("Terminal screenshot unavailable");
                }
                return this.reply({ requestId: req.requestId, ok: true, value: base64 });
              })
              .catch((err: unknown) => {
                this.reply({
                  requestId: req.requestId,
                  ok: false,
                  error: err instanceof Error ? err.message : String(err),
                });
              });
            return;
          }
          if (!termNative?.terminalScreenshotPng) {
            throw new Error("Terminal screenshot unavailable");
          }
          const base64 = termNative.terminalScreenshotPng(req.komaId);
          this.reply({ requestId: req.requestId, ok: true, value: base64 });
          return;
        }
        default:
          throw new Error(`Unsupported terminal IPC operation: ${req.op}`);
      }
    } catch (err) {
      this.reply({
        requestId: req.requestId,
        ok: false,
        error: err instanceof Error ? err.message : String(err),
      });
    }
  }

  private getWebView(komaId: KomaId): WebContentsView {
    const raw = this.deps.rawWebViews.get(komaId);
    if (!raw || raw.webContents.isDestroyed()) {
      throw new Error(`Web view not open: ${komaId}`);
    }
    return raw;
  }

  private async handleWebRequest(req: DesktopWebIpcRequest): Promise<void> {
    if (req.op === "new") {
      if (!this.deps.rawWebViews.has(req.komaId)) {
        this.deps.views.createView(req.komaId, "about:blank");
      }
      const raw = this.getWebView(req.komaId);
      const targetUrl = req.url ?? "about:blank";
      if (!isSupportedNavigationScheme(targetUrl)) {
        throw new Error(`Unsupported URL scheme: ${targetUrl}`);
      }
      if (req.komaApi) {
        this.deps.webBridges?.enableKomaApi(req.komaId, targetUrl);
      }
      if (!req.wait) {
        if (targetUrl !== "about:blank" && raw.webContents.getURL() !== targetUrl) {
          void raw.webContents.loadURL(targetUrl).catch(() => {});
        }
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: targetUrl,
          secondary: raw.webContents.getTitle(),
        });
        return;
      }
      await this.waitForLoadUrl(req.requestId, req.komaId, raw, targetUrl);
      return;
    }

    const initialUrl = this.deps.prepareDeferredWeb(req.komaId);
    const raw = this.getWebView(req.komaId);
    // A first reload is the initial navigation. Other commands must share the
    // same load, not run against the temporary blank document.
    const op = initialUrl && req.op === "reload" ? "navigate" : req.op;
    if (op !== "navigate" && op !== "reload") {
      if (initialUrl) {
        const load = raw.webContents.loadURL(initialUrl).finally(() => this.restoring.delete(raw));
        this.restoring.set(raw, load);
      }
      const ready = this.restoring.get(raw);
      if (ready) await ready;
    }
    switch (op) {
      case "navigate": {
        this.cancelForKoma(req.komaId, "Navigation cancelled by new navigation");
        const targetUrl = req.url ?? initialUrl ?? "about:blank";
        if (!isSupportedNavigationScheme(targetUrl)) {
          throw new Error(`Unsupported URL scheme: ${targetUrl}`);
        }
        this.deps.webManager.clearError(req.komaId);
        if (!req.wait) {
          void raw.webContents.loadURL(targetUrl).catch(() => {});
          this.reply({
            requestId: req.requestId,
            ok: true,
            value: targetUrl,
          });
          return;
        }
        await this.waitForLoadUrl(req.requestId, req.komaId, raw, targetUrl);
        return;
      }
      case "back": {
        this.deps.webManager.goBack(req.komaId);
        this.reply({ requestId: req.requestId, ok: true });
        return;
      }
      case "forward": {
        this.deps.webManager.goForward(req.komaId);
        this.reply({ requestId: req.requestId, ok: true });
        return;
      }
      case "reload": {
        this.cancelForKoma(req.komaId, "Navigation cancelled by reload");
        if (req.komaApi === true) {
          this.deps.webBridges?.enableKomaApi(req.komaId, raw.webContents.getURL());
        } else if (req.komaApi === false) {
          this.deps.webBridges?.disableKomaApi(req.komaId);
        }
        if (!req.wait) {
          this.deps.webManager.reload(req.komaId);
          this.reply({ requestId: req.requestId, ok: true });
          return;
        }
        const waitPromise = this.waitForLoad(
          req.requestId,
          req.komaId,
          raw,
          raw.webContents.getURL(),
        );
        this.deps.webManager.reload(req.komaId);
        await waitPromise;
        return;
      }
      case "url": {
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: raw.webContents.getURL(),
          secondary: raw.webContents.getTitle(),
        });
        return;
      }
      case "devtools": {
        if (this.deps.openDevToolsKoma) {
          this.deps.openDevToolsKoma(req.komaId);
        } else {
          this.deps.webManager.openDevTools(req.komaId);
        }
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: raw.webContents.getURL(),
          secondary: raw.webContents.getTitle(),
        });
        return;
      }
      case "eval": {
        const expr = req.script ?? "undefined";
        const wrapped = `(() => {
          const __r = (${expr});
          if (__r === undefined) return "undefined";
          if (typeof __r === "string") return __r;
          return JSON.stringify(__r);
        })()`;
        const value = await raw.webContents.mainFrame.executeJavaScript(wrapped, true);
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: typeof value === "string" ? value : JSON.stringify(value),
        });
        return;
      }
      case "type": {
        const text = req.text ?? "";
        for (const ch of text) {
          raw.webContents.sendInputEvent({ type: "char", keyCode: ch });
        }
        this.reply({ requestId: req.requestId, ok: true });
        return;
      }
      case "snapshot": {
        const result = await this.evaluateSnapshotAcrossFrames(req, raw);
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: JSON.stringify(result),
        });
        return;
      }
      case "read":
      case "text": {
        const result = await this.evaluateReadOrTextAcrossFrames(req, raw);
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: JSON.stringify(result),
        });
        return;
      }
      case "click":
      case "fill":
      case "press":
      case "scroll": {
        const result = await this.evaluateActionAcrossFrames(req, raw);
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: JSON.stringify(result),
        });
        return;
      }
      case "script-target": {
        const port = this.deps.remoteDebuggingPort?.() ?? null;
        if (!port) {
          throw new Error("Remote debugging port is not enabled");
        }
        const dbg = raw.webContents.debugger;
        if (!dbg.isAttached()) {
          dbg.attach("1.3");
        }
        const res: unknown = await dbg.sendCommand("Target.getTargetInfo");
        const targetId =
          isObjectRecord(res) && isObjectRecord(res.targetInfo)
            ? res.targetInfo.targetId
            : undefined;
        if (typeof targetId !== "string" || !targetId) {
          throw new Error("Failed to resolve CDP targetId");
        }
        this.reply({
          requestId: req.requestId,
          ok: true,
          value: targetId,
          secondary: String(port),
        });
        return;
      }
      default:
        throw new Error(`Unsupported web IPC operation: ${req.op}`);
    }
  }

  private waitForLoadUrl(
    requestId: number,
    komaId: string,
    raw: WebContentsView,
    targetUrl: string,
  ): Promise<void> {
    const waitPromise = this.waitForLoad(requestId, komaId, raw, targetUrl);
    void raw.webContents.loadURL(targetUrl).catch(() => {
      // Handled by did-fail-load / cancellation in waitForLoad.
    });
    return waitPromise;
  }

  private waitForLoad(
    requestId: number,
    komaId: string,
    raw: WebContentsView,
    expectedUrl?: string,
  ): Promise<void> {
    this.cancelForKoma(komaId, "Navigation cancelled by new navigation");
    return new Promise((resolve) => {
      let settled = false;
      const wc = raw.webContents;

      const finish = (reply: DesktopIpcReply): void => {
        if (settled) {
          return;
        }
        settled = true;
        this.pendingLoads.delete(komaId);
        wc.removeListener("did-finish-load", onFinish);
        wc.removeListener("did-fail-load", onFail);
        wc.removeListener("destroyed", onDestroyed);
        this.reply(reply);
        resolve();
      };

      const onFinish = (): void => {
        finish({
          requestId,
          ok: true,
          value: wc.getURL(),
          secondary: wc.getTitle(),
        });
      };

      const onFail = (
        _event: unknown,
        errorCode: number,
        errorDescription: string,
        validatedURL: string,
        isMainFrame: boolean,
      ): void => {
        if (!isMainFrame) return;
        // -3 (ERR_ABORTED) fires for the superseded previous navigation when a new loadURL starts.
        if (errorCode === -3 && expectedUrl && validatedURL && validatedURL !== expectedUrl) {
          return;
        }
        const message =
          errorCode === -3
            ? "Navigation aborted"
            : `Load failed (${errorCode}): ${errorDescription}`;
        finish({ requestId, ok: false, error: message });
      };

      const onDestroyed = (): void => {
        finish({ requestId, ok: false, error: `Koma closed: ${komaId}` });
      };

      this.pendingLoads.set(komaId, {
        requestId,
        komaId,
        cancel: (reason) => finish({ requestId, ok: false, error: reason }),
      });

      wc.on("did-finish-load", onFinish);
      wc.on("did-fail-load", onFail);
      wc.on("destroyed", onDestroyed);
    });
  }

  private async evaluateSnapshotAcrossFrames(
    req: DesktopWebIpcRequest,
    raw: WebContentsView,
  ): Promise<{ ok: boolean; snapshot?: string; error?: string }> {
    const mainFrame = raw.webContents.mainFrame;
    const expr = req.script ?? "({ ok: false, error: 'Missing snapshot script' })";
    const mainResult = parseWebScriptResult(await mainFrame.executeJavaScript(expr, true));
    const frames = mainFrame.framesInSubtree.slice(1);
    if (frames.length === 0 || !mainResult.ok) {
      return mainResult;
    }

    const frameMap = new Map<string, number>();
    const mainOrigin = safeOrigin(mainFrame.url);
    const lines = mainResult.snapshot ? [mainResult.snapshot] : [];
    const initialRef: unknown = await mainFrame.executeJavaScript(
      "window.__komaNextRef || 1",
      true,
    );
    if (typeof initialRef !== "number" || !Number.isSafeInteger(initialRef) || initialRef < 1) {
      throw new Error("Invalid snapshot reference counter");
    }
    let nextRef = initialRef;

    for (const frame of frames) {
      if (frame.detached || !frame.url || frame.url === "about:blank") {
        continue;
      }
      if (safeOrigin(frame.url) === mainOrigin) {
        // Same-origin iframes are already walked by WebDOM.js in mainFrame.
        continue;
      }
      const frameExpr = `(() => {
        window.__komaNextRef = ${nextRef};
        const r = (${expr});
        return { result: r, nextRef: window.__komaNextRef || ${nextRef} };
      })()`;
      try {
        // The next frame starts with the reference counter returned by this frame.
        // oxlint-disable-next-line no-await-in-loop
        const out: unknown = await frame.executeJavaScript(frameExpr, true);
        if (
          !isObjectRecord(out) ||
          typeof out.nextRef !== "number" ||
          !Number.isSafeInteger(out.nextRef)
        ) {
          continue;
        }
        const result = parseWebScriptResult(out.result);
        if (result.ok && result.snapshot && result.snapshot.trim().length > 0) {
          for (const match of result.snapshot.matchAll(/@e\d+/g)) {
            frameMap.set(match[0], frame.routingId);
          }
          lines.push(`[iframe] ${frame.url}\n${result.snapshot}`);
          nextRef = Math.max(nextRef, out.nextRef);
        }
      } catch {
        // Ignore detached or restricted subframes.
      }
    }

    if (frameMap.size > 0) {
      this.refFrameMap.set(req.komaId, frameMap);
    } else {
      this.refFrameMap.delete(req.komaId);
    }

    return {
      ok: true,
      snapshot: lines.filter((s) => s.length > 0).join("\n"),
    };
  }

  private async evaluateReadOrTextAcrossFrames(
    req: DesktopWebIpcRequest,
    raw: WebContentsView,
  ): Promise<Record<string, unknown>> {
    const mainFrame = raw.webContents.mainFrame;
    const expr = req.script ?? "({ ok: false, error: 'Missing read script' })";
    const mainResult = parseWebScriptResult(await mainFrame.executeJavaScript(expr, true));
    if (req.op !== "text" || !mainResult.ok) {
      return mainResult;
    }

    const mainOrigin = safeOrigin(mainFrame.url);
    const parts = [typeof mainResult.text === "string" ? mainResult.text : ""];
    for (const frame of mainFrame.framesInSubtree.slice(1)) {
      if (frame.detached || !frame.url || frame.url === "about:blank") {
        continue;
      }
      if (safeOrigin(frame.url) === mainOrigin) {
        continue;
      }
      try {
        // Read one frame at a time to bound concurrent renderer work.
        // oxlint-disable-next-line no-await-in-loop
        const subText: unknown = await frame.executeJavaScript(
          "document.body ? document.body.innerText : ''",
          true,
        );
        if (typeof subText === "string" && subText.trim().length > 0) {
          parts.push(subText.trim());
        }
      } catch {
        // Ignore restricted subframes.
      }
    }
    return {
      ...mainResult,
      text: parts.filter((s) => s.length > 0).join("\n"),
    };
  }

  private async evaluateActionAcrossFrames(
    req: DesktopWebIpcRequest,
    raw: WebContentsView,
  ): Promise<{ ok: boolean; error?: string }> {
    const mainFrame = raw.webContents.mainFrame;
    const expr = req.script ?? "({ ok: false, error: 'Missing action script' })";

    if (req.target && req.target.startsWith("@e")) {
      const routingId = this.refFrameMap.get(req.komaId)?.get(req.target);
      if (routingId !== undefined) {
        const targetFrame = mainFrame.framesInSubtree.find((f) => f.routingId === routingId);
        if (targetFrame && !targetFrame.detached) {
          return parseWebScriptResult(await targetFrame.executeJavaScript(expr, true));
        }
      }
    }

    const mainResult = parseWebScriptResult(await mainFrame.executeJavaScript(expr, true));
    if (mainResult.ok || req.op === "press") {
      return mainResult;
    }

    const mainOrigin = safeOrigin(mainFrame.url);
    for (const frame of mainFrame.framesInSubtree.slice(1)) {
      if (frame.detached || !frame.url || frame.url === "about:blank") {
        continue;
      }
      if (safeOrigin(frame.url) === mainOrigin) {
        continue;
      }
      try {
        // Stop at the first frame where the action succeeds.
        // oxlint-disable-next-line no-await-in-loop
        const subResult = parseWebScriptResult(await frame.executeJavaScript(expr, true));
        if (subResult.ok) {
          return subResult;
        }
      } catch {
        // Ignore detached or restricted subframes.
      }
    }
    return mainResult;
  }
}

interface WebScriptResult extends Record<string, unknown> {
  ok: boolean;
  snapshot?: string;
  error?: string;
}

function isWebScriptResult(value: unknown): value is WebScriptResult {
  return (
    isObjectRecord(value) &&
    typeof value.ok === "boolean" &&
    (value.snapshot === undefined || typeof value.snapshot === "string") &&
    (value.error === undefined || typeof value.error === "string")
  );
}

function parseWebScriptResult(value: unknown): WebScriptResult {
  if (!isWebScriptResult(value)) throw new Error("Invalid Web Koma script result");
  return value;
}

function safeOrigin(rawUrl: string): string {
  try {
    return new URL(rawUrl).origin;
  } catch {
    return "";
  }
}
