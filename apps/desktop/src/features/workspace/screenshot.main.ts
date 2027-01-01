import { clipboard, ClipboardItem, dialog, type BrowserWindow, type NativeImage } from "electron";
import { writeFile } from "node:fs/promises";
import { basename } from "node:path";
import type { DesktopWorkspaceSnapshot, KomaId } from "../../platform/contract.js";

export async function screenshotFocusedKoma(
  win: BrowserWindow,
  snapshot: DesktopWorkspaceSnapshot,
  capture: (id: KomaId, kind: "web" | "terminal") => Promise<NativeImage | null>,
  copy: boolean,
) {
  const sheet = snapshot.sheets[snapshot.activeSheetIndex];
  const koma = sheet?.komas.find((k) => k.id === sheet.focusedKomaId);
  if (!koma) return "No focused Koma";
  const image = await capture(koma.id, koma.kind);
  if (!image) return "Koma screenshot unavailable";
  const scales = image.getScaleFactors();
  const scaleFactor = scales.length > 0 ? Math.max(...scales) : 1;
  const png = image.toPNG({ scaleFactor });
  if (!png.length) return "Failed to encode screenshot";
  if (copy) {
    const blob = new Blob([new Uint8Array(png)], { type: "image/png" });
    await clipboard.write([new ClipboardItem({ "image/png": blob })]);
    return "Copied screenshot to clipboard";
  }
  const slug = koma.label
    .replace(/[^a-zA-Z0-9_-]/gu, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40);
  const { canceled, filePath } = await dialog.showSaveDialog(win, {
    defaultPath: `koma-${slug || "screenshot"}-${Math.floor(Date.now() / 1000)}.png`,
    filters: [{ name: "PNG", extensions: ["png"] }],
  });
  if (canceled) return undefined;
  await writeFile(filePath, png);
  return `Saved ${basename(filePath)}`;
}
