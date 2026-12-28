import { readdirSync, readFileSync, rmSync, unlinkSync } from "node:fs";
import { mkdir, rename, unlink, writeFile } from "node:fs/promises";
import { join } from "node:path";

const JPEG_DATA_URL_PREFIX = "data:image/jpeg;base64,";
const SAFE_KOMA_ID_RE = /^[A-Za-z0-9_-]+$/;

export interface OverviewDiskCacheStore {
  load(validKomaIds: ReadonlySet<string>): Map<string, string>;
  save(komaId: string, dataUrl: string): Promise<void>;
  remove(komaId: string): Promise<void>;
  clear(): void;
}

export function createOverviewDiskCache(dir: string): OverviewDiskCacheStore {
  let writeSeq = 0;

  const filePathFor = (komaId: string): string | null => {
    if (!SAFE_KOMA_ID_RE.test(komaId)) return null;
    return join(dir, `${komaId}.jpg`);
  };

  return {
    load(validKomaIds) {
      const restored = new Map<string, string>();
      let entries: string[];
      try {
        entries = readdirSync(dir);
      } catch {
        return restored;
      }

      for (const entry of entries) {
        const fullPath = join(dir, entry);
        if (entry.endsWith(".tmp")) {
          try {
            unlinkSync(fullPath);
          } catch {
            // Ignore leftover temp cleanup failures.
          }
          continue;
        }
        if (!entry.endsWith(".jpg")) continue;
        const komaId = entry.slice(0, -".jpg".length);
        if (!SAFE_KOMA_ID_RE.test(komaId) || !validKomaIds.has(komaId)) {
          try {
            unlinkSync(fullPath);
          } catch {
            // Ignore orphan file cleanup failures.
          }
          continue;
        }
        try {
          const data = readFileSync(fullPath);
          if (data.length > 0) {
            restored.set(komaId, `${JPEG_DATA_URL_PREFIX}${data.toString("base64")}`);
          }
        } catch {
          // Ignore unreadable or corrupted cache files.
        }
      }

      return restored;
    },

    async save(komaId, dataUrl) {
      const target = filePathFor(komaId);
      if (!target || !dataUrl.startsWith(JPEG_DATA_URL_PREFIX)) return;
      const base64 = dataUrl.slice(JPEG_DATA_URL_PREFIX.length);
      if (base64.length === 0) return;

      const tmp = join(dir, `.${komaId}.${String(process.pid)}.${String(++writeSeq)}.tmp`);
      try {
        await mkdir(dir, { recursive: true, mode: 0o700 });
        await writeFile(tmp, Buffer.from(base64, "base64"), { mode: 0o600 });
        await rename(tmp, target);
      } catch {
        await unlink(tmp).catch(() => {});
      }
    },

    async remove(komaId) {
      const target = filePathFor(komaId);
      if (!target) return;
      try {
        await unlink(target);
      } catch {
        // Ignore ENOENT or transient removal errors.
      }
    },

    clear() {
      try {
        rmSync(dir, { recursive: true, force: true });
      } catch {
        // Ignore cleanup errors.
      }
    },
  };
}
