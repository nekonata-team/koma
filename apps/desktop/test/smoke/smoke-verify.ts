import type { WebContentsView } from "electron";
import { DESKTOP_IPC_CHANNEL, type KomaId } from "../../src/platform/contract.js";
import { waitFor, type SmokeContext } from "./context.js";
import { verifyTerminal, verifyTerminalOutput, painted } from "./terminal.js";
import { verifyWeb } from "./web.js";
import { verifyScreenshots } from "./screenshot.js";
import { verifySheetTransitions } from "./sheet.js";
import { verifyOverviewGestures } from "./overview-gestures.js";

async function verifyPalette(ctx: SmokeContext, live: WebContentsView, terminalId: KomaId) {
  const { win, stack, terminals } = ctx;
  const ui = stack.overlay.webContents;
  const first = stack.active;
  ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
  await waitFor(() => stack.modal, "Palette");
  if (
    !first.group.children.includes(live) ||
    !live.getVisible() ||
    win.contentView.children.at(-1) !== stack.overlay
  ) {
    throw new Error("Palette displaced the live Web view");
  }
  terminals.writeInput(terminalId, "ok\r");
  if (!(await painted(stack, 42, 17, 19))) throw new Error("Palette paused terminal rendering");
  await ui.executeJavaScript(
    "window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))",
  );
  await waitFor(() => !stack.modal, "Palette dismissal");
}

export async function runSmokeEndToEnd(ctx: SmokeContext): Promise<void> {
  await verifyTerminalOutput();

  const ui = ctx.stack.overlay.webContents;
  const ready: unknown = await ui.executeJavaScript(
    "new Promise((resolve) => {" +
      "const check = () => {" +
      "  const state = document.body.dataset.ready;" +
      "  if (state === 'true' || state === 'error') return resolve(state);" +
      "  setTimeout(check, 20);" +
      "};" +
      "setTimeout(() => resolve('timeout'), 3000);" +
      "check();" +
      "})",
  );
  if (ready !== "true") {
    throw new Error(`Smoke check failed: renderer ready state=${String(ready)}`);
  }

  const terminalId = await verifyTerminal(ctx);
  const { webId, live } = await verifyWeb(ctx);
  await verifyPalette(ctx, live, terminalId);
  await verifyScreenshots(ctx, webId, terminalId);
  await verifySheetTransitions(ctx, live);
  await verifyOverviewGestures(ui);
}
