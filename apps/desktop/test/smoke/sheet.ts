import type { WebContentsView } from "electron";
import assert from "node:assert/strict";
import { verifyTerminalFocus } from "./terminal.js";
import { waitFor, type SmokeContext } from "./context.js";

export async function verifySheetTransitions(ctx: SmokeContext, live: WebContentsView) {
  const { stack, executeCommand } = ctx;
  const first = stack.active;
  executeCommand({ op: "add-sheet" });
  await waitFor(() => stack.active !== first && !!stack.previousId, "sheet slide");
  if (!first.group.getVisible() || !live.getVisible()) {
    throw new Error("Outgoing Sheet disappeared during slide");
  }
  executeCommand({ op: "switch-sheet", index: 0 });
  await waitFor(() => stack.active === first && !stack.previousId, "slide reversal");
  if (first.group.getBounds().y !== 0 || !first.group.children.includes(live)) {
    throw new Error("Sheet did not settle");
  }
  stack.scroll(80);
  const savedScrollX = first.scrollX;
  assert.ok(savedScrollX > 0);
  // Let each Sheet transition settle before switching again.
  /* oxlint-disable no-await-in-loop */
  for (const index of [1, 2, 0]) {
    if (index === 2) executeCommand({ op: "add-sheet" });
    else executeCommand({ op: "switch-sheet", index });
    await waitFor(() => stack.active.index === index && !stack.previousId, "Sheet switch");
  }
  /* oxlint-enable no-await-in-loop */
  assert.equal(stack.active.scrollX, savedScrollX, "Sheet lost its horizontal scroll position");

  // Switching to a fresh Sheet and creating a new terminal must focus `.terminal-ime` without clicking.
  executeCommand({ op: "switch-sheet", index: 2 });
  await waitFor(() => stack.active.index === 2 && !stack.previousId, "switch to Sheet 2");
  await verifyTerminalFocus(ctx);
  executeCommand({ op: "switch-sheet", index: 0 });
  await waitFor(() => stack.active.index === 0 && !stack.previousId, "return to Sheet 0");
}
