import { isObjectRecord } from "../../shared/record.js";
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, it } from "node:test";
import { WebPermissionManager } from "./web-permissions.main.js";
import { KomaId } from "../../platform/contract.js";

const tempDirs: string[] = [];

function makeTempDir(prefix: string): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    assert.ok(dir);
    rmSync(dir, { recursive: true, force: true });
  }
});

void describe("WebPermissionManager (Profile / Private isolation)", () => {
  void it("starts without grants when the permission store is malformed", () => {
    const stateDir = makeTempDir("koma-web-invalid-");
    writeFileSync(join(stateDir, "site_permissions.json"), "{ invalid");
    const manager = new WebPermissionManager({ stateDir });
    assert.equal(manager.getStoredPermission("https://app.test", "geolocation"), null);
  });

  void it("checks microphone and camera grants independently", () => {
    const manager = new WebPermissionManager({ isPrivate: true, stateDir: undefined });
    const origin = "https://call.example.test";
    manager.setStoredPermission(origin, ["microphone"], true);
    manager.setStoredPermission(origin, ["camera"], false);
    let check!: NonNullable<Parameters<Electron.Session["setPermissionCheckHandler"]>[0]>;
    manager.attachToSession({
      setPermissionCheckHandler: (handler: typeof check) => {
        check = handler;
      },
    });
    assert.equal(check(null, "media", origin, { isMainFrame: true, mediaType: "audio" }), true);
    assert.equal(check(null, "media", origin, { isMainFrame: true, mediaType: "video" }), false);
    assert.equal(check(null, "media", origin, { isMainFrame: true, mediaType: "unknown" }), false);
  });

  void it("resets only the selected origin and permission, including after restart", async () => {
    const stateDir = makeTempDir("koma-reset-");
    const origin = "https://call.example.test";
    const other = origin + ":8443";
    const manager = new WebPermissionManager({ stateDir });
    manager.setStoredPermission(origin, ["camera"], false);
    manager.setStoredPermission(origin, ["microphone"], true);
    manager.setStoredPermission(other, ["camera"], true);
    manager.resetStoredPermission(origin, "camera");

    let prompts = 0;
    const restarted = new WebPermissionManager({
      stateDir,
      onPrompt: () => {
        prompts++;
        return true;
      },
    });
    const camera = { mediaTypes: ["video"] };
    assert.equal(restarted.getStoredPermission(origin, "media", camera), null);
    assert.equal(restarted.getStoredPermission(origin, "media", { mediaTypes: ["audio"] }), true);
    assert.equal(restarted.getStoredPermission(other, "media", camera), true);
    assert.equal(await restarted.requestPermission(origin + "/room", "media", camera), true);
    assert.equal(prompts, 1);
  });

  void it("isolates permissions between Profile A, Profile B, and Private without disk leakage", async () => {
    const dirA = makeTempDir("koma-web-prof-a-");
    const dirB = makeTempDir("koma-web-prof-b-");
    const privateDir = makeTempDir("koma-web-priv-");

    const managerA = new WebPermissionManager({
      stateDir: dirA,
      isPrivate: false,
      onPrompt: () => true,
    });
    const managerB = new WebPermissionManager({
      stateDir: dirB,
      isPrivate: false,
      onPrompt: () => false,
    });
    const managerPrivate = new WebPermissionManager({
      stateDir: privateDir,
      isPrivate: true,
      onPrompt: () => true,
    });

    const origin = "https://meet.example.test";
    assert.equal(
      await managerA.requestPermission(origin, "media", { mediaTypes: ["video", "audio"] }),
      true,
    );
    assert.equal(await managerA.requestPermission(origin, "geolocation"), true);
    assert.equal(await managerA.requestPermission(origin, "display-capture"), true);

    assert.equal(managerA.getStoredPermission(origin, "media", { mediaTypes: ["video"] }), true);
    assert.equal(managerA.getStoredPermission(origin, "geolocation"), true);
    assert.equal(managerA.getStoredPermission(origin, "display-capture"), true);
    assert.equal(managerA.checkPermission(origin, "media", { mediaTypes: ["video"] }), true);
    assert.equal(managerA.checkPermission(origin, "geolocation"), true);
    assert.equal(managerA.checkPermission(origin, "display-capture"), true);

    // Profile B must not inherit Profile A's permissions.
    // Undecided managed permissions pass checkPermission (to avoid reporting "denied" before prompt),
    // while explicit denial blocks subsequent checks.
    assert.equal(managerB.getStoredPermission(origin, "media", { mediaTypes: ["video"] }), null);
    assert.equal(managerB.checkPermission(origin, "media", { mediaTypes: ["video"] }), true);
    assert.equal(await managerB.requestPermission(origin, "geolocation"), false);
    assert.equal(managerB.getStoredPermission(origin, "geolocation"), false);
    assert.equal(managerB.checkPermission(origin, "geolocation"), false);
    managerB.resetStoredPermission(origin, "geolocation");
    assert.equal(
      new WebPermissionManager({ stateDir: dirB }).getStoredPermission(origin, "geolocation"),
      null,
    );
    assert.equal(
      new WebPermissionManager({ stateDir: dirA }).getStoredPermission(origin, "geolocation"),
      true,
    );

    // Reloading Profile A from disk restores persisted permissions.
    const reloadedA = new WebPermissionManager({ stateDir: dirA, isPrivate: false });
    assert.equal(reloadedA.getStoredPermission(origin, "media", { mediaTypes: ["audio"] }), true);
    assert.equal(reloadedA.getStoredPermission(origin, "display-capture"), true);

    const savedJson: unknown = JSON.parse(
      readFileSync(join(dirA, "site_permissions.json"), "utf8"),
    );
    assert.ok(isObjectRecord(savedJson) && savedJson[origin]);

    // Private mode keeps permissions in memory only and never writes to disk.
    assert.equal(await managerPrivate.requestPermission(origin, "geolocation"), true);
    assert.equal(managerPrivate.getStoredPermission(origin, "geolocation"), true);
    managerPrivate.resetStoredPermission(origin, "geolocation");
    assert.equal(managerPrivate.getStoredPermission(origin, "geolocation"), null);
    assert.equal(existsSync(join(privateDir, "site_permissions.json")), false);

    // Unknown / other permissions are never persisted.
    assert.equal(await managerA.requestPermission(origin, "unknown-feature"), false);
    assert.equal(managerA.checkPermission(origin, "unknown-feature"), false);

    // Known device feature prompts temporarily without persisting to disk.
    assert.equal(await managerA.requestPermission(origin, "clipboard-read"), true);
    assert.equal(managerA.checkPermission(origin, "clipboard-read"), false);
    assert.equal(managerB.requestPermission(origin, "clipboard-read").constructor, Promise);
    assert.equal(await managerB.requestPermission(origin, "clipboard-read"), false);

    // Local network and loopback permissions stay separate, persist per origin, and stay isolated across Profiles.
    assert.equal(managerA.getStoredPermission(origin, "loopback-network"), null);
    assert.equal(managerA.checkPermission(origin, "loopback-network"), true);
    assert.equal(await managerA.requestPermission(origin, "loopback-network"), true);
    assert.equal(managerA.getStoredPermission(origin, "loopback-network"), true);
    assert.equal(managerA.getStoredPermission(origin, "local-network"), null);
    assert.equal(managerA.getStoredPermission(origin, "local-network-access"), null);
    assert.equal(managerB.getStoredPermission(origin, "loopback-network"), null);
    assert.equal(await managerB.requestPermission(origin, "loopback-network"), false);
    assert.equal(managerB.checkPermission(origin, "loopback-network"), false);
    assert.equal(managerB.checkPermission(origin, "local-network-access"), false);
    assert.equal(managerB.checkPermission(origin, "local-network"), true);
    const reloadedLocalNetworkA = new WebPermissionManager({ stateDir: dirA, isPrivate: false });
    assert.equal(reloadedLocalNetworkA.getStoredPermission(origin, "loopback-network"), true);
    assert.equal(reloadedLocalNetworkA.getStoredPermission(origin, "local-network"), null);
  });

  void it("auto-grants clipboard-sanitized-write without prompting while still requiring a valid origin", async () => {
    let prompts = 0;
    const manager = new WebPermissionManager({
      isPrivate: true,
      onPrompt: () => {
        prompts++;
        return false;
      },
    });
    const origin = "https://docs.example.test";
    assert.equal(manager.checkPermission(origin, "clipboard-sanitized-write"), true);
    assert.equal(await manager.requestPermission(origin, "clipboard-sanitized-write"), true);
    assert.equal(prompts, 0);
    assert.equal(manager.getStoredPermission(origin, "clipboard-sanitized-write"), null);

    // Invalid or opaque origins are still denied.
    assert.equal(manager.checkPermission("null", "clipboard-sanitized-write"), false);
    assert.equal(
      await manager.requestPermission("about:blank", "clipboard-sanitized-write"),
      false,
    );
    assert.equal(prompts, 0);

    // Clipboard read still prompts and is never auto-granted.
    assert.equal(manager.checkPermission(origin, "clipboard-read"), false);
    assert.equal(await manager.requestPermission(origin, "clipboard-read"), false);
    assert.equal(prompts, 1);
  });

  void it("leaves a permission undecided when its requester disappears", async () => {
    let resolvePrompt!: (answer: boolean | null) => void;
    const confirmation = new Promise<boolean | null>((resolve) => {
      resolvePrompt = resolve;
    });
    const manager = new WebPermissionManager({
      isPrivate: true,
      onPrompt: () => confirmation,
    });
    const origin = "https://example.test";
    const permission = manager.requestPermission(origin, "geolocation");

    resolvePrompt(null);
    assert.equal(await permission, false);
    assert.equal(manager.getStoredPermission(origin, "geolocation"), null);
  });

  void it("answers Electron once when the authentication prompt throws", async () => {
    const wc = new EventEmitter();
    const manager = new WebPermissionManager({
      isPrivate: true,
      onAuthRequest: () => {
        throw new Error("Prompt unavailable");
      },
    });
    manager.attachToWebContents(wc, KomaId("web"));
    const replies: string[][] = [];
    wc.emit(
      "login",
      { preventDefault() {} },
      { url: "https://example.test" },
      { host: "example.test" },
      (...credentials: string[]) => replies.push(credentials),
    );
    await Promise.resolve();
    assert.deepEqual(replies, [[]]);
  });

  void it("does not show progress when the save dialog is cancelled", () => {
    const session = new EventEmitter();
    const updates: string[] = [];
    new WebPermissionManager({
      isPrivate: true,
      onDownloadUpdate: ({ state }) => updates.push(state),
    }).attachToSession(session);
    const item = Object.assign(new EventEmitter(), { getSavePath: () => "" });
    session.emit("will-download", {}, item, {});
    item.emit("updated", {}, "progressing");
    item.emit("done", {}, "cancelled");
    assert.deepEqual(updates, []);
  });
});
