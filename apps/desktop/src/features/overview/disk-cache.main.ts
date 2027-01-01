import { readdirSync, readFileSync, rmSync } from "node:fs";
import { mkdir, rename, rm, unlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { isValidKomaId, type KomaId } from "../../shared/ids.js";

const JPEG_DATA_URL_PREFIX = "data:image/jpeg;base64,";

function rethrowNonFsError(err: unknown): void {
  if (!(err instanceof Error && "code" in err)) throw err;
}

export interface OverviewDiskCacheStore {
  load(validKomaIds: ReadonlySet<KomaId>): Map<KomaId, string>;
  save(komaId: KomaId, dataUrl: string): Promise<void>;
  remove(komaId: KomaId): Promise<void>;
  clear(): Promise<void>;
}

export function createOverviewDiskCache(dir: string): OverviewDiskCacheStore {
  let writeSeq = 0;
  const pending = new Map<KomaId, Promise<void>>();
  let clearing = Promise.resolve();

  // Serialize mutations per Koma, with clear as a barrier across all Komas.
  function enqueue(komaId: KomaId, mutate: () => Promise<void>): Promise<void> {
    const operation = (pending.get(komaId) ?? clearing).then(mutate).finally(() => {
      if (pending.get(komaId) === operation) pending.delete(komaId);
    });
    pending.set(komaId, operation);
    return operation;
  }

  const filePathFor = (komaId: KomaId): string | null => {
    if (!isValidKomaId(komaId)) return null;
    return join(dir, `${komaId}.jpg`);
  };

  return {
    load(validKomaIds) {
      const restored = new Map<KomaId, string>();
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
            rmSync(fullPath, { force: true });
          } catch (err: unknown) {
            rethrowNonFsError(err);
          }
          continue;
        }
        if (!entry.endsWith(".jpg")) continue;
        const komaId = entry.slice(0, -".jpg".length);
        if (!isValidKomaId(komaId) || !validKomaIds.has(komaId)) {
          try {
            rmSync(fullPath, { force: true });
          } catch (err: unknown) {
            rethrowNonFsError(err);
          }
          continue;
        }
        try {
          const data = readFileSync(fullPath);
          if (data.length > 0) {
            restored.set(komaId, `${JPEG_DATA_URL_PREFIX}${data.toString("base64")}`);
          }
        } catch (err: unknown) {
          rethrowNonFsError(err);
        }
      }

      return restored;
    },

    async save(komaId, dataUrl) {
      const target = filePathFor(komaId);
      if (!target || !dataUrl.startsWith(JPEG_DATA_URL_PREFIX)) return;
      const base64 = dataUrl.slice(JPEG_DATA_URL_PREFIX.length);
      if (base64.length === 0) return;

      return enqueue(komaId, async () => {
        const tmp = join(dir, `.${komaId}.${String(process.pid)}.${String(++writeSeq)}.tmp`);
        try {
          await mkdir(dir, { recursive: true, mode: 0o700 });
          await writeFile(tmp, Buffer.from(base64, "base64"), { mode: 0o600 });
          await rename(tmp, target);
        } catch {
          await unlink(tmp).catch(() => {});
        }
      });
    },

    async remove(komaId) {
      const target = filePathFor(komaId);
      if (!target) return;
      return enqueue(komaId, () => unlink(target).catch(() => {}));
    },

    clear() {
      clearing = Promise.all([clearing, ...pending.values()])
        .then(() => rm(dir, { recursive: true, force: true }))
        .catch(() => {});
      pending.clear();
      return clearing;
    },
  };
}
