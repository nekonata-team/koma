import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { DesktopLifecycleCoordinator, ViewLifecycleManager } from "../workspace/lifecycle.main.js";
import {
  applyElectronProfilePaths,
  parseStartupArgs,
  startProfileSession,
} from "./profile.main.js";
import { createFakeNativeBridge } from "../../../test/helpers/desktop-bridge.js";

void describe("Profile startup and isolation", () => {
  void it("isolates two Profiles and Private and delegates duplicate Profile requests", () => {
    const fake = createFakeNativeBridge();
    const work = startProfileSession(fake.bridge, parseStartupArgs(["--profile", "work"], {}));
    const personal = startProfileSession(
      fake.bridge,
      parseStartupArgs(["--profile", "personal"], {}),
    );
    const priv = startProfileSession(fake.bridge, parseStartupArgs(["--private"], {}));

    assert.equal(work.kind, "started");
    assert.equal(personal.kind, "started");
    assert.equal(priv.kind, "started");
    if (work.kind !== "started" || personal.kind !== "started" || priv.kind !== "started") {
      return;
    }

    assert.notEqual(work.session.userDataDir, personal.session.userDataDir);
    assert.notEqual(work.session.userDataDir, priv.session.userDataDir);
    assert.notEqual(work.session.webPartition, personal.session.webPartition);
    assert.notEqual(work.session.socketPath, personal.session.socketPath);
    assert.ok(work.session.webPartition.startsWith("persist:"));
    assert.ok(!priv.session.webPartition.startsWith("persist:"));

    const pathsSet: string[] = [];
    applyElectronProfilePaths(
      {
        setPath(_name, p) {
          pathsSet.push(p);
        },
      },
      work.session,
    );
    assert.deepEqual(pathsSet, [work.session.userDataDir]);

    // Duplicate launch of `work` delegates to the existing session.
    const dup = startProfileSession(fake.bridge, parseStartupArgs(["--profile", "work"], {}));
    assert.equal(dup.kind, "delegated");

    let focused = 0;
    const coordinator = new DesktopLifecycleCoordinator({
      sessionId: work.session.sessionId,
      native: fake.bridge,
      views: new ViewLifecycleManager({
        partition: work.session.webPartition,
        createView: () => ({ setBounds() {}, setVisible() {}, close() {} }),
      }),
      initialConfig: work.session.config,
      onFocusWindow: () => {
        focused += 1;
      },
    });

    assert.equal(coordinator.pollOnce(), true);
    assert.equal(focused, 1);
    assert.equal(coordinator.pollOnce(), false);
  });

  void it("parses --profile=name and treats falsey KOMA_PRIVATE values as non-private", () => {
    assert.deepEqual(parseStartupArgs(["--profile=work"], {}), {
      profile: "work",
      private: false,
      smoke: false,
    });
    assert.throws(() => parseStartupArgs(["--profile="], {}));
    assert.throws(() => parseStartupArgs(["--profile=a", "--profile", "b"], {}));
    assert.equal(parseStartupArgs([], { KOMA_PRIVATE: "0" }).private, false);
    assert.equal(parseStartupArgs([], { KOMA_PRIVATE: "false" }).private, false);
    assert.equal(parseStartupArgs([], { KOMA_PRIVATE: "no" }).private, false);
    assert.equal(parseStartupArgs([], { KOMA_PRIVATE: " OFF " }).private, false);
    assert.equal(parseStartupArgs([], { KOMA_PRIVATE: "1" }).private, true);
    assert.equal(parseStartupArgs([], { KOMA_PRIVATE: "true" }).private, true);
  });

  void it("forwards optional hostDark to startDesktopSession", () => {
    const fake = createFakeNativeBridge();
    const seen: Array<boolean | undefined> = [];
    const orig = fake.bridge.startDesktopSession.bind(fake.bridge);
    fake.bridge.startDesktopSession = (options) => {
      seen.push(options.hostDark);
      return orig(options);
    };
    startProfileSession(fake.bridge, parseStartupArgs(["--private"], {}), {}, undefined, false);
    startProfileSession(fake.bridge, parseStartupArgs(["--private"], {}), {}, undefined, true);
    startProfileSession(fake.bridge, parseStartupArgs(["--private"], {}), {});
    assert.deepEqual(seen, [false, true, undefined]);
  });
});
