import { clipboard, dialog, nativeImage } from "electron";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { mock } from "node:test";
import { DESKTOP_IPC_CHANNEL, type KomaId } from "../../src/platform/contract.js";
import { waitFor, type SmokeContext } from "./context.js";

export async function verifyScreenshots(ctx: SmokeContext, webId: KomaId, terminalId: KomaId) {
  const { stack } = ctx;
  const first = stack.active;
  const ui = stack.overlay.webContents;
  const filePath = join(ctx.tempDir, "capture.png");
  let copied: Electron.ClipboardItem[] = [];
  mock.method(dialog, "showSaveDialog", async () => ({ canceled: false, filePath }));
  mock.method(clipboard, "write", async (items: Electron.ClipboardItem[]) => {
    copied = items;
  });
  try {
    // Each capture changes the same focused Koma, modal and clipboard.
    /* oxlint-disable no-await-in-loop */
    for (const [id, rgb] of [
      [webId, [15, 92, 177]],
      [terminalId, [42, 17, 19]],
    ] as const) {
      await ui.executeJavaScript(
        `window.komaDesktop.executeCommand({op:"focus-koma", komaId:${JSON.stringify(id)}})`,
      );
      await waitFor(() => first.contentBoundsByKomaId.has(id), "screenshot target");
      const frame = first.contentBoundsByKomaId.get(id);
      assert.ok(frame);
      for (const command of ["Screenshot koma", "Copy koma screenshot"]) {
        ui.send(`${DESKTOP_IPC_CHANNEL}:workspace-shortcut`, "palette");
        await waitFor(() => stack.modal, "screenshot Palette");
        await ui.executeJavaScript(`(() => {
          const input = document.querySelector(".palette-input");
          input.value = "> ${command}";
          input.dispatchEvent(new Event("input", { bubbles: true }));
          window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
        })()`);
        await waitFor(() => !stack.modal, command);
        let data: Buffer;
        if (command === "Screenshot koma") data = await readFile(filePath);
        else {
          const item = copied.pop();
          assert.ok(item);
          data = Buffer.from(await (await item.getType("image/png")).arrayBuffer());
        }
        const image = nativeImage.createFromBuffer(data);
        const { width, height } = image.getSize();
        const scale: number = width / Math.round(frame.width);
        assert.ok(scale >= 1 && Math.abs(height - Math.round(frame.height) * scale) < 2);
        const p = Math.round(5 * scale);
        const [b, g, r] = image.toBitmap().subarray((p * width + p) * 4);
        assert.deepEqual([r, g, b], rgb, command);
      }
    }
    /* oxlint-enable no-await-in-loop */
  } finally {
    mock.restoreAll();
  }
}
