import { loadTerminalBridge } from "../../src/platform/native.js";
import { clipboard } from "electron";
import assert from "node:assert/strict";
import { mock } from "node:test";
import { KomaId } from "../../src/platform/contract.js";
import { waitFor, type SmokeContext } from "./context.js";

export async function verifyTerminalOutput(): Promise<void> {
  const terminal = loadTerminalBridge();
  const komaId = "smoke-output";
  terminal.terminalSpawn({
    komaId,
    cols: 80,
    rows: 24,
    cellPxW: 8,
    cellPxH: 16,
    bounds: { x: 0, y: 0, width: 640, height: 384, dpiScale: 1 },
    cwd: __dirname,
    command: "node pty-fixture.js output",
  });
  try {
    // ConPTY renders a console buffer rather than relaying Kitty graphics APCs.
    if (process.platform === "win32") {
      console.info("SKIP: Kitty image over ConPTY");
    } else {
      // Poll with frames first: image bytes are only included on first presentation.
      await waitFor(() => {
        const image = terminal.terminalPoll(komaId, true).frame?.images[0];
        if (!image) return false;
        assert.ok(image.rgba instanceof Uint8Array);
        assert.deepEqual([...image.rgba], [1, 2, 3, 255]);
        return true;
      }, "terminal image bytes");
    }
    await waitFor(() => {
      terminal.terminalPoll(komaId);
      return terminal.terminalSnapshotText(komaId).includes("Koma 端末");
    }, "UTF-8 terminal output");
  } finally {
    terminal.terminalClose(komaId);
  }
}

async function openTerminal(ctx: SmokeContext, scenario: "input" | "focus") {
  const target = `:terminal "${__dirname}" node pty-fixture.js ${scenario}`;
  await ctx.stack.overlay.webContents.executeJavaScript(
    `window.komaDesktop.executeCommand({ op: "palette-open", target: ${JSON.stringify(target)} })`,
  );
  ctx.reconciler.publishChange();
}

export function painted(stack: SmokeContext["stack"], r: number, g: number, b: number) {
  return stack.active.strip.webContents.executeJavaScript(`(async () => {
    const timeout = performance.now() + 3000;
    while (performance.now() < timeout) {
      const canvas = document.querySelector('canvas[data-terminal-id]');
      const ctx = canvas?.getContext('2d');
      const p = Math.round(5 * devicePixelRatio);
      const pixel = ctx?.getImageData(p, p, 1, 1).data;
      if (pixel?.[0] === ${r} && pixel[1] === ${g} && pixel[2] === ${b}) return true;
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    return false;
  })()`);
}

export async function verifyTerminal(ctx: SmokeContext) {
  const { stack, terminals, executeCommand, win } = ctx;
  await openTerminal(ctx, "input");
  if (!(await painted(stack, 253, 17, 19))) {
    throw new Error("Smoke check failed: terminal did not paint the PTY output");
  }

  const cursors: unknown = await stack.active.strip.webContents.executeJavaScript(`(async () => {
    const canvas = document.querySelector("canvas[data-terminal-id]");
    const rect = canvas.getBoundingClientRect();
    const mac = navigator.platform.startsWith("Mac");
    canvas.dispatchEvent(new PointerEvent("pointermove", {
      clientX: rect.left + 60, clientY: rect.top + 6, metaKey: mac, ctrlKey: !mac,
    }));
    const until = performance.now() + 2000;
    while (canvas.style.cursor !== "pointer" && performance.now() < until)
      await new Promise(resolve => setTimeout(resolve, 10));
    const hover = canvas.style.cursor;
    window.dispatchEvent(new KeyboardEvent("keyup", { key: mac ? "Meta" : "Control" }));
    return [hover, canvas.style.cursor];
  })()`);
  assert.deepEqual(cursors, ["pointer", "text"]);

  const first = stack.active;
  const terminalId = first.contentBoundsByKomaId.keys().next().value;
  if (!terminalId) throw new Error("Missing terminal viewport");
  const copyOnSelect = terminals.copyOnSelect;
  let selection = "";
  mock.method(clipboard, "writeText", async (text: string) => {
    selection = text;
  });
  try {
    terminals.copyOnSelect = true;
    await first.strip.webContents.executeJavaScript(`(async () => {
      const canvas = document.querySelector("canvas[data-terminal-id]");
      for (const action of ["press", "release"]) {
        await window.komaDesktop.terminalSurface(canvas.dataset.terminalId, {
          kind: "mouse", taps: 2, input: {
            action, button: "left", anyButtonPressed: action === "press",
            x: 32, y: 0, cellWidthPx: 8, cellHeightPx: 16, widthPx: canvas.width, heightPx: canvas.height,
            mods: { shift: false, alt: false, logo: false, control: false },
          },
        });
      }
    })()`);
    assert.match(selection, /https/);
  } finally {
    terminals.copyOnSelect = copyOnSelect;
    mock.restoreAll();
  }
  await first.strip.webContents.executeJavaScript(`(() => {
    const input = document.querySelector(".terminal-ime");
    input.value = "ok";
    input.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
    for (const type of ["keydown", "keyup"])
      input.dispatchEvent(new KeyboardEvent(type, { code: "Enter", key: "Enter", bubbles: true }));
  })()`);
  assert.ok(await painted(stack, 100, 17, 19), "one Enter must submit committed terminal text");
  executeCommand({
    op: "set-koma-width",
    komaId: KomaId(terminalId),
    width: win.getContentBounds().width - 100,
  });
  return terminalId;
}

export async function verifyTerminalFocus(ctx: SmokeContext) {
  const { stack, terminals, executeCommand } = ctx;
  await openTerminal(ctx, "focus");
  assert.ok(await painted(stack, 77, 88, 99), "new terminal on switched Sheet did not paint");
  const activeFocused: unknown = await stack.active.strip.webContents
    .executeJavaScript(`(async () => {
    const until = performance.now() + 2000;
    while (performance.now() < until) {
      if (document.activeElement?.classList.contains("terminal-ime")) return true;
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    return false;
  })()`);
  assert.ok(activeFocused, "newly created terminal must focus .terminal-ime automatically");
  await stack.active.strip.webContents.executeJavaScript(`(() => {
    const input = document.activeElement;
    input.value = "hi";
    input.dispatchEvent(new InputEvent("input", { inputType: "insertText" }));
    for (const type of ["keydown", "keyup"])
      input.dispatchEvent(new KeyboardEvent(type, { code: "Enter", key: "Enter", bubbles: true }));
  })()`);
  assert.ok(await painted(stack, 11, 22, 33), "typing into focused new terminal must reach PTY");

  // Reopening a closed terminal must spawn a fresh PTY session.
  const closedSheet2Id = stack.active.contentBoundsByKomaId.keys().next().value;
  assert.ok(closedSheet2Id);
  executeCommand({ op: "close-koma", komaId: KomaId(closedSheet2Id) });
  await waitFor(() => !terminals.getSnapshot(closedSheet2Id), "close terminal before reopen");
  const reopened = executeCommand({ op: "reopen-closed-koma" });
  const reopenedId = reopened.snapshot.sheets[reopened.snapshot.activeSheetIndex]?.focusedKomaId;
  assert.ok(reopenedId && terminals.getSnapshot(reopenedId), "reopened terminal must spawn PTY");
}
