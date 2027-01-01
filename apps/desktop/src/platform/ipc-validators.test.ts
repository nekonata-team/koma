import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { toNativeCommandRequest } from "../shared/contract.js";
import { parseDesktopCommand, validateIpcRequest } from "./ipc-validators.js";

void describe("Desktop command and overview IPC validation", () => {
  void it("requires stable IDs for notification and status commands", () => {
    assert.throws(() => parseDesktopCommand({ op: "focus-notification-source" }), /notificationId/);
    assert.throws(() => parseDesktopCommand({ op: "focus-status-source", index: 0 }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "clear-active-status" }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "clear-completed-status" }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "focus-koma", komaId: "bad id!" }), /komaId/);
    assert.throws(() => parseDesktopCommand({ op: "focus-koma", komaId: "k1", extra: 1 }));
  });

  void it("preserves client-only reveal: false on focus-koma and resolves resize usableWidth on N-API conversion", () => {
    const parsed = parseDesktopCommand({ op: "focus-koma", komaId: "k2", reveal: false });
    assert.deepEqual(parsed, { op: "focus-koma", komaId: "k2", reveal: false });
    if (parsed.op === "focus-koma") {
      assert.deepEqual(toNativeCommandRequest(parsed), { op: "focus-koma", komaId: "k2" });
    }
    const keyboardParsed = parseDesktopCommand({ op: "focus-koma", komaId: "k2" });
    assert.deepEqual(keyboardParsed, { op: "focus-koma", komaId: "k2" });
    const resizeParsed = parseDesktopCommand({ op: "resize-focused-koma", step: 1 });
    assert.deepEqual(resizeParsed, { op: "resize-focused-koma", step: 1 });
    if (resizeParsed.op === "resize-focused-koma") {
      assert.deepEqual(toNativeCommandRequest(resizeParsed, 980), {
        op: "resize-focused-koma",
        step: 1,
        usableWidth: 980,
      });
    }
  });

  void it("validates overview IPC payloads strictly", () => {
    const okPrep = validateIpcRequest("prepare-overview", [["k1", "k2"], 3]);
    assert.equal(okPrep.op, "prepare-overview");

    const okPrepRevs = validateIpcRequest("prepare-overview", [["k1"], 4, { k1: 0, k2: 2 }]);
    assert.equal(okPrepRevs.op, "prepare-overview");
    assert.deepEqual(okPrepRevs.knownRevisions, { k1: 0, k2: 2 });

    const okHide = validateIpcRequest("set-overview-native-hidden", [true, 3]);
    assert.equal(okHide.op, "set-overview-native-hidden");

    assert.throws(() => validateIpcRequest("prepare-overview", [["bad id!"], 1]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], -1]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, "bad"]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, { "bad id!": 0 }]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, { k1: -1 }]));
    assert.throws(() => validateIpcRequest("prepare-overview", [["k1"], 1, { k1: 1.5 }]));
    assert.throws(() => validateIpcRequest("set-overview-native-hidden", ["true", 1]));
  });
});
