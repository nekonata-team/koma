import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { KomaId, SheetId } from "../../platform/contract.js";
import { ViewLifecycleManager } from "./lifecycle.main.js";
import { WorkspaceReconciler, formatProfileLabel, formatWindowTitle } from "./reconciler.main.js";
import { makeKoma } from "../../../test/helpers/sheet.js";
import { stubConfig } from "../../../test/helpers/desktop-bridge.js";

function makeReconcilerFixture(options?: {
  profileLabel?: string;
  getMode?: () => "content-input" | "koma-mode" | "width-mode" | "overview";
  getSheetLabel?: () => string;
  onUpdate?: (revealFocused?: boolean) => void;
  onCommand?: (req: unknown) => void;
  onTitle?: (title: string) => void;
}) {
  const uiWc = { isFocused: () => true, focus: () => {}, send: () => {} };
  const snap = () => ({
    mode: options?.getMode?.() ?? ("content-input" as const),
    activeSheetIndex: 0,
    sheets: [
      {
        id: SheetId("s1"),
        label: options?.getSheetLabel?.() ?? "Main",
        focusedKomaId: KomaId("k1"),
        komas: [makeKoma("k1", "fixed", 600), makeKoma("k2", "fixed", 600)],
      },
    ],
    drawer: [],
    notifications: [],
    statuses: [],
    config: { ...stubConfig(10), defaultRadius: 0, themeAppearance: "dark" as const },
  });
  return new WorkspaceReconciler({
    win: {
      isDestroyed: () => false,
      isVisible: () => true,
      isFocused: () => true,
      setTitle: (title: string) => options?.onTitle?.(title),
    },
    profileLabel: options?.profileLabel ?? "Default",
    sessionId: "sess",
    native: { getDesktopWorkspace: snap },
    stack: {
      active: { group: {}, contentBoundsByKomaId: new Map(), strip: { webContents: uiWc } },
      overlay: { webContents: uiWc },
      modal: false,
      previousId: undefined,
      contentBoundsByKomaId: () => new Map(),
      update: (_s: unknown, _b: unknown, _h: unknown, revealFocused?: boolean) => {
        options?.onUpdate?.(revealFocused);
      },
    },
    webRegistry: {
      failedWebUrls: new Map(),
      ensureView: () => {},
      webManager: { getState: () => undefined },
      bridges: {
        setVimiumOverride: () => {},
        enableKomaApi: () => {},
        isVimiumEnabled: () => true,
      },
      reparentToActiveLayer: () => {},
      views: new ViewLifecycleManager({
        partition: "test",
        createView: () => {
          throw new Error("Unexpected view creation");
        },
      }),
      getRawView: () => undefined,
    },
    terminals: {
      listKomaIds: () => [],
      updateOverlay: () => {},
      closeTerminal: () => false,
    },
    overview: { isNativeHidden: () => false, captureBackground: () => {}, prune: () => {} },
    getDefaultBounds: () => ({ x: 0, y: 0, width: 800, height: 600, dpiScale: 1 }),
    executeCommand: (req) => options?.onCommand?.(req),
  });
}

void describe("Workspace reconciliation", () => {
  void it("suppresses horizontal reveal on pointer-driven focusWorkspaceKoma and queued changes", async () => {
    const calls: { reveal: boolean | undefined }[] = [];
    const commands: unknown[] = [];
    const reconciler = makeReconcilerFixture({
      onUpdate: (reveal) => calls.push({ reveal }),
      onCommand: (req) => commands.push(req),
    });

    reconciler.focusWorkspaceKoma(KomaId("k2"));
    assert.deepEqual(commands, [{ op: "focus-koma", komaId: "k2", reveal: false }]);

    reconciler.scheduleChange(false);
    await Promise.resolve();
    assert.deepEqual(calls, [{ reveal: false }]);

    // Subsequent queued keyboard change still reveals.
    reconciler.scheduleChange(false);
    reconciler.scheduleChange(true);
    await Promise.resolve();
    assert.deepEqual(calls, [{ reveal: false }, { reveal: true }]);
  });

  void it("updates the window title with profile, sheet label, and mode only when changed", () => {
    assert.equal(formatProfileLabel("default", false), "Default");
    assert.equal(formatProfileLabel("work", false), "work");
    assert.equal(formatProfileLabel("work", true), "Private");
    assert.equal(formatProfileLabel(undefined, false), "Private");

    assert.equal(formatWindowTitle("Default", "content-input"), "Koma [Default] — CONTENT INPUT");
    assert.equal(
      formatWindowTitle("Default", "content-input", "Main"),
      "Koma [Default / Main] — CONTENT INPUT",
    );
    assert.equal(formatWindowTitle("work", "koma-mode", "Docs"), "Koma [work / Docs] — KOMA MODE");
    assert.equal(
      formatWindowTitle("Private", "width-mode", "Sheet 1"),
      "Koma [Private / Sheet 1] — WIDTH MODE",
    );
    assert.equal(formatWindowTitle("Default", "overview", ""), "Koma [Default] — OVERVIEW");

    const titles: string[] = [];
    let mode: "content-input" | "koma-mode" | "width-mode" | "overview" = "content-input";
    let sheetLabel = "Main";
    const reconciler = makeReconcilerFixture({
      profileLabel: "work",
      getMode: () => mode,
      getSheetLabel: () => sheetLabel,
      onTitle: (title) => titles.push(title),
    });

    reconciler.sync();
    reconciler.sync(); // duplicate title must not re-invoke setTitle
    sheetLabel = "Docs";
    reconciler.sync();
    mode = "koma-mode";
    reconciler.sync();
    mode = "width-mode";
    reconciler.sync();
    mode = "overview";
    reconciler.sync();
    mode = "content-input";
    reconciler.sync();

    assert.deepEqual(titles, [
      "Koma [work / Main] — CONTENT INPUT",
      "Koma [work / Docs] — CONTENT INPUT",
      "Koma [work / Docs] — KOMA MODE",
      "Koma [work / Docs] — WIDTH MODE",
      "Koma [work / Docs] — OVERVIEW",
      "Koma [work / Docs] — CONTENT INPUT",
    ]);
  });

  void it("surfaces unexpected errors inside reconciler.sync instead of swallowing them", () => {
    const broken = makeReconcilerFixture({
      onUpdate: () => {
        throw new TypeError("unexpected render bug");
      },
    });
    assert.throws(() => broken.sync(), { name: "TypeError", message: "unexpected render bug" });
  });
});
