import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  DesktopLifecycleCoordinator,
  executeSheetClose,
  ViewLifecycleManager,
  type ViewContainerLike,
  type WebViewHandleLike,
} from "./lifecycle.main.js";
import { KomaId, SheetId } from "../../platform/contract.js";
import { createFakeNativeBridge, stubConfig } from "../../../test/helpers/desktop-bridge.js";

void describe("Workspace lifecycle and Sheet close", () => {
  void it("delivers command results without a redraw and publishes config-only changes", () => {
    const fake = createFakeNativeBridge();
    const batch = fake.bridge.pollDesktopEvents("work");
    fake.bridge.pollDesktopEvents = () => batch;
    const toasts: string[] = [];
    const changes: boolean[] = [];
    const coordinator = new DesktopLifecycleCoordinator({
      sessionId: "work",
      native: fake.bridge,
      views: new ViewLifecycleManager({
        partition: "persist:koma-work",
        createView: () => ({ setBounds() {}, setVisible() {}, close() {} }),
      }),
      initialConfig: stubConfig(),
      onFocusWindow: () => {},
      onStateChanged: (reveal) => changes.push(reveal),
      onToast: (message) => toasts.push(message),
    });

    batch.toast = "command result";
    coordinator.pollOnce();
    assert.deepEqual(toasts, ["command result"]);
    assert.deepEqual(changes, []);

    fake.setGap(24);
    batch.configReloaded = true;
    batch.toast = "reloaded";
    coordinator.pollOnce();
    assert.equal(coordinator.getConfig().defaultGap, 24);
    assert.deepEqual(changes, [false]);
    assert.deepEqual(toasts, ["command result", "reloaded"]);
  });

  void it("preserves sessions across offscreen and drawer stow, recovers from creation failure, and releases once", () => {
    const attached = new Set<WebViewHandleLike>();
    const closeCounts = new Map<string, number>();
    let failNextCreate = false;

    const container: ViewContainerLike = {
      addChildView(v) {
        attached.add(v);
      },
      removeChildView(v) {
        attached.delete(v);
      },
    };

    const released: string[] = [];
    const views = new ViewLifecycleManager({
      partition: "persist:koma-profile-work",
      container,
      onViewClosed: (id) => released.push(id),
      createView(komaId) {
        if (failNextCreate) {
          throw new Error("Injected WebContentsView creation failure");
        }
        return {
          setBounds() {},
          setVisible() {},
          close() {
            closeCounts.set(komaId, (closeCounts.get(komaId) ?? 0) + 1);
          },
        };
      },
    });

    const komaFail = KomaId("koma-fail");
    const koma1 = KomaId("koma-1");
    const koma2 = KomaId("koma-2");

    // Creation failure recovery leaves no orphan entry.
    failNextCreate = true;
    assert.throws(
      () =>
        views.createView(komaFail, "https://example.com", {
          x: 0,
          y: 0,
          width: 400,
          height: 300,
        }),
      /Injected/,
    );
    assert.equal(views.getSnapshot(komaFail), undefined);
    assert.equal(attached.size, 0);

    // Normal creation, offscreen scroll, and drawer stow keep session alive.
    failNextCreate = false;
    const created = views.createView(koma1, "https://example.com", {
      x: 0,
      y: 0,
      width: 400,
      height: 300,
    });
    assert.equal(created.state, "active");
    assert.equal(created.visibility, "visible");
    assert.equal(attached.size, 1);

    const offscreen = views.setPlacement(koma1, "sheet", { visibleInViewport: false });
    assert.equal(offscreen?.visibility, "offscreen");
    assert.equal(offscreen?.disposed, false);
    assert.equal(closeCounts.get("koma-1") ?? 0, 0);
    assert.equal(attached.size, 0);

    const stowed = views.setPlacement(koma1, "drawer");
    assert.equal(stowed?.state, "stowed");
    assert.equal(stowed?.visibility, "hidden");
    assert.equal(stowed?.disposed, false);
    assert.equal(closeCounts.get("koma-1") ?? 0, 0);

    const restored = views.setPlacement(koma1, "sheet", {
      bounds: { x: 10, y: 0, width: 400, height: 300 },
    });
    assert.equal(restored?.state, "active");
    assert.equal(restored?.visibility, "visible");
    assert.equal(attached.size, 1);
    assert.equal(closeCounts.get("koma-1") ?? 0, 0);
    assert.deepEqual(released, []);

    // Single-release guarantee on closeView and coordinator.shutdown().
    assert.equal(views.closeView(koma1), true);
    assert.equal(views.closeView(koma1), false);
    assert.equal(closeCounts.get("koma-1"), 1);

    views.createView(koma2, "https://example.org", { x: 0, y: 0, width: 400, height: 300 });
    const fake = createFakeNativeBridge();
    const coordinator = new DesktopLifecycleCoordinator({
      sessionId: "work",
      native: fake.bridge,
      views,
      initialConfig: stubConfig(16),
      onFocusWindow: () => {},
    });

    // Config reload failure keeps previous valid config.
    fake.setGap(24);
    const reloaded = coordinator.reloadConfig();
    assert.equal(reloaded.ok, true);
    assert.equal(coordinator.getConfig().defaultGap, 24);
    fake.setConfigFailure(true);
    const failedReload = coordinator.reloadConfig();
    assert.equal(failedReload.ok, false);
    assert.equal(coordinator.getConfig().defaultGap, 24);

    // Idempotent shutdown releases views and native session at most once.
    assert.equal(coordinator.shutdown(), true);
    assert.equal(coordinator.shutdown(), false);
    assert.equal(closeCounts.get("koma-2"), 1);
    assert.deepEqual(released, ["koma-1", "koma-2"]);
    assert.deepEqual(fake.shutdownCalls, ["work"]);
  });

  const web = {
    id: KomaId("web"),
    kind: "web" as const,
    label: "",
    detail: "",
    headerPrimary: "",
    headerSecondary: "",
    widthKind: "proportional" as const,
    widthValue: 1,
    maximized: false,
    komaApiEnabled: false,
  };
  const webSheet = { id: SheetId("first"), label: "First", komas: [web] };
  const closeSheet = { op: "close-sheet" as const, sheetId: webSheet.id, komaIds: [web.id] };

  void it("keeps a Sheet changed during either confirmation and returns the latest snapshot", async () => {
    const initial = createFakeNativeBridge().bridge.getDesktopWorkspace("work");
    initial.sheets.push(webSheet);
    const added = { ...web, id: KomaId("added") };
    const changed = { ...initial, sheets: [{ ...webSheet, komas: [web, added] }] };
    let current = initial;
    const result = await executeSheetClose(closeSheet, {
      workspace: () => current,
      confirmBeforeUnload: async () => {
        current = changed;
        return true;
      },
      isActive: () => true,
      execute: () => assert.fail("closed an unconfirmed Koma"),
    });
    assert.equal(result.snapshot, changed);

    const replaced = { ...initial, sheets: [{ ...webSheet, komas: [added] }] };
    const stale = await executeSheetClose(closeSheet, {
      workspace: () => replaced,
      confirmBeforeUnload: () => assert.fail("prompted for a replacement Koma"),
      isActive: () => true,
      execute: () => assert.fail("closed a replacement Koma"),
    });
    assert.equal(stale.snapshot, replaced);
  });

  void it("drops a confirmed Sheet close when shutdown happens during the page check", async () => {
    const fake = createFakeNativeBridge();
    const started = fake.bridge.startDesktopSession({});
    const views = new ViewLifecycleManager({
      partition: started.webPartition,
      createView: () => ({ setBounds() {}, setVisible() {}, close() {} }),
    });
    let active = true;
    const coordinator = new DesktopLifecycleCoordinator({
      sessionId: started.sessionId,
      native: fake.bridge,
      views,
      initialConfig: started.config,
      onFocusWindow: () => {},
      onShutdown: () => {
        active = false;
      },
    });
    const snapshot = fake.bridge.getDesktopWorkspace(started.sessionId);
    snapshot.sheets.push(webSheet);
    let confirm!: (allowed: boolean) => void;
    const confirmation = new Promise<boolean>((resolve) => {
      confirm = resolve;
    });
    const close = executeSheetClose(closeSheet, {
      workspace: () => snapshot,
      confirmBeforeUnload: (ids) => {
        assert.deepEqual(ids, ["web"]);
        return confirmation;
      },
      isActive: () => active,
      execute: () => assert.fail("a command reached the closed session"),
    });

    coordinator.shutdown();
    confirm(true);
    assert.deepEqual(await close, { status: "ok", snapshot, terminalLaunches: [] });
    assert.deepEqual(fake.shutdownCalls, [started.sessionId]);
  });
});
