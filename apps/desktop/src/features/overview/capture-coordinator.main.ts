import type {
  KomaId,
  OverviewCapturedSnapshot,
  OverviewPrepareResult,
  OverviewRevisions,
  OverviewVisibilityResult,
} from "../../platform/contract.js";
import type { OverviewDiskCacheStore } from "./disk-cache.main.js";

const OVERVIEW_CAPTURE_COOLDOWN_MS = 30_000;

export type OverviewInvalidationReason = "navigation" | "spa-navigation" | "disposed";

interface CacheEntry {
  dataUrl: string | null;
  revision: number;
  capturedAt?: number | undefined;
  invalidatedReason?: OverviewInvalidationReason;
}

class OverviewSnapshotCache {
  private readonly entries = new Map<KomaId, CacheEntry>();
  private readonly revisions = new Map<KomaId, number>();

  getRevision(komaId: KomaId): number {
    return this.revisions.get(komaId) ?? 0;
  }

  get(komaId: KomaId): CacheEntry | undefined {
    const entry = this.entries.get(komaId);
    if (!entry) {
      return undefined;
    }
    return { ...entry };
  }

  getAllCached(): Map<KomaId, { dataUrl: string; revision: number }> {
    const result = new Map<KomaId, { dataUrl: string; revision: number }>();
    for (const [komaId, entry] of this.entries.entries()) {
      if (entry.dataUrl !== null) {
        result.set(komaId, { dataUrl: entry.dataUrl, revision: entry.revision });
      }
    }
    return result;
  }

  keys(): Iterable<KomaId> {
    return this.entries.keys();
  }

  set(komaId: KomaId, revision: number, dataUrl: string | null, capturedAt?: number): boolean {
    const currentRevision = this.getRevision(komaId);
    if (revision !== currentRevision) {
      return false;
    }
    this.entries.set(komaId, { dataUrl, revision, capturedAt });
    return true;
  }

  invalidate(komaId: KomaId, reason: OverviewInvalidationReason): number {
    const nextRevision = this.getRevision(komaId) + 1;
    this.revisions.set(komaId, nextRevision);
    if (reason === "disposed") {
      this.entries.delete(komaId);
    } else {
      this.entries.set(komaId, {
        dataUrl: null,
        revision: nextRevision,
        invalidatedReason: reason,
      });
    }
    return nextRevision;
  }

  clear(): void {
    this.entries.clear();
    this.revisions.clear();
  }
}

export interface OverviewCaptureCoordinatorOptions {
  isViewVisible: (komaId: KomaId) => boolean;
  captureView: (komaId: KomaId) => Promise<string | null>;
  setNativeViewsHidden: (hidden: boolean) => void;
  diskCache?: OverviewDiskCacheStore | undefined;
  diskCacheEnabled?: boolean | undefined;
  now?: () => number;
  cooldownMs?: number;
}

export class OverviewCaptureCoordinator {
  private readonly cache = new OverviewSnapshotCache();
  private readonly isViewVisible: (komaId: KomaId) => boolean;
  private readonly captureView: (komaId: KomaId) => Promise<string | null>;
  private readonly setNativeViewsHidden: (hidden: boolean) => void;
  private readonly diskCache: OverviewDiskCacheStore | undefined;
  private readonly now: () => number;
  private readonly cooldownMs: number;
  private readonly pendingInvalidations = new Set<KomaId>();
  private readonly inFlight = new Set<KomaId>();
  private diskCacheEnabled: boolean;
  private latestSeq = 0;
  private nativeHidden = false;

  constructor(options: OverviewCaptureCoordinatorOptions) {
    this.isViewVisible = options.isViewVisible;
    this.captureView = options.captureView;
    this.setNativeViewsHidden = options.setNativeViewsHidden;
    this.diskCache = options.diskCache;
    this.diskCacheEnabled = options.diskCacheEnabled ?? true;
    this.now = options.now ?? Date.now;
    this.cooldownMs = options.cooldownMs ?? OVERVIEW_CAPTURE_COOLDOWN_MS;
  }

  restoreFromDisk(validKomaIds: ReadonlySet<KomaId>): void {
    if (!this.diskCache) return;
    if (!this.diskCacheEnabled) {
      void this.diskCache.clear();
      return;
    }
    for (const [komaId, dataUrl] of this.diskCache.load(validKomaIds).entries()) {
      // Restored entries omit capturedAt so visible komas still recapture on first Overview.
      this.cache.set(komaId, this.cache.getRevision(komaId), dataUrl, undefined);
    }
  }

  async setDiskCacheEnabled(enabled: boolean): Promise<void> {
    this.diskCacheEnabled = enabled;
    if (!enabled) {
      await this.diskCache?.clear();
    }
  }

  invalidate(komaId: KomaId, reason: OverviewInvalidationReason): void {
    this.cache.invalidate(komaId, reason);
    this.pendingInvalidations.add(komaId);
    void this.diskCache?.remove(komaId);
  }

  prune(validKomaIds: ReadonlySet<KomaId>): void {
    for (const komaId of new Set([...this.cache.keys(), ...this.inFlight])) {
      if (!validKomaIds.has(komaId)) {
        this.invalidate(komaId, "disposed");
      }
    }
  }

  getCachedSnapshot(komaId: KomaId): { dataUrl: string | null; revision: number } | undefined {
    const entry = this.cache.get(komaId);
    if (!entry) return undefined;
    return { dataUrl: entry.dataUrl, revision: entry.revision };
  }

  isNativeHidden(): boolean {
    return this.nativeHidden;
  }

  private shouldSkipRecapture(komaId: KomaId): boolean {
    if (this.inFlight.has(komaId)) return true;
    const entry = this.cache.get(komaId);
    if (!entry || entry.dataUrl === null || entry.capturedAt === undefined) return false;
    return this.now() - entry.capturedAt < this.cooldownMs;
  }

  private async captureOne(
    komaId: KomaId,
    snapshots?: Record<KomaId, OverviewCapturedSnapshot>,
    invalidatedIds?: Set<KomaId>,
  ): Promise<void> {
    // Only capture komas that are actually visible in the active sheet viewport.
    // Hidden/offscreen/unvisited komas must never be captured (avoids surface errors).
    if (!this.isViewVisible(komaId)) return;
    if (this.shouldSkipRecapture(komaId)) return;

    const revBefore = this.cache.getRevision(komaId);
    this.inFlight.add(komaId);
    try {
      const dataUrl = await this.captureView(komaId);
      const revAfter = this.cache.getRevision(komaId);
      if (revAfter !== revBefore) {
        invalidatedIds?.add(komaId);
        if (snapshots) {
          snapshots[komaId] = {
            komaId,
            dataUrl: null,
            revision: revAfter,
          };
        }
        return;
      }
      const stored = this.cache.set(
        komaId,
        revBefore,
        dataUrl,
        dataUrl === null ? undefined : this.now(),
      );
      if (stored && dataUrl !== null && this.diskCacheEnabled) {
        void this.diskCache?.save(komaId, dataUrl);
      }
      if (snapshots) {
        snapshots[komaId] = {
          komaId,
          dataUrl,
          revision: revBefore,
        };
      }
    } catch (err: unknown) {
      if (snapshots) {
        const message = err instanceof Error ? err.message : String(err);
        snapshots[komaId] = {
          komaId,
          dataUrl: null,
          revision: this.cache.getRevision(komaId),
          error: message,
        };
      }
    } finally {
      this.inFlight.delete(komaId);
    }
  }

  captureBackground(komaIds: readonly KomaId[]): void {
    if (this.nativeHidden) return;
    for (const komaId of new Set(komaIds)) {
      void this.captureOne(komaId);
    }
  }

  async prepareOverview(
    visibleKomaIds: readonly KomaId[],
    transitionSeq: number,
    knownRevisions?: Readonly<OverviewRevisions>,
  ): Promise<OverviewPrepareResult> {
    if (transitionSeq > this.latestSeq) {
      this.latestSeq = transitionSeq;
    }

    const snapshots: Record<KomaId, OverviewCapturedSnapshot> = {};
    for (const [komaId, cached] of this.cache.getAllCached().entries()) {
      if (
        knownRevisions &&
        Object.hasOwn(knownRevisions, komaId) &&
        knownRevisions[komaId] === cached.revision
      ) {
        continue;
      }
      snapshots[komaId] = {
        komaId,
        dataUrl: cached.dataUrl,
        revision: cached.revision,
      };
    }

    const invalidatedIds = new Set<KomaId>(this.pendingInvalidations);
    this.pendingInvalidations.clear();

    const uniqueIds = [...new Set(visibleKomaIds)];
    await Promise.all(
      uniqueIds.map(async (komaId) => this.captureOne(komaId, snapshots, invalidatedIds)),
    );

    return {
      transitionSeq,
      snapshots,
      invalidatedIds: [...invalidatedIds],
    };
  }

  setNativeHidden(hidden: boolean, transitionSeq: number): OverviewVisibilityResult {
    if (transitionSeq < this.latestSeq) {
      return { hidden: this.nativeHidden, stale: true };
    }
    if (transitionSeq > this.latestSeq) {
      this.latestSeq = transitionSeq;
    }

    if (hidden) {
      if (!this.nativeHidden) {
        this.setNativeViewsHidden(true);
        this.nativeHidden = true;
      }
      return { hidden: true, stale: false };
    }

    if (this.nativeHidden) {
      this.setNativeViewsHidden(false);
      this.nativeHidden = false;
    } else {
      // Always ensure native views are restored on exit/cancel even if never hidden.
      this.setNativeViewsHidden(false);
    }
    return { hidden: false, stale: false };
  }

  reset(): void {
    if (this.nativeHidden) {
      this.setNativeViewsHidden(false);
      this.nativeHidden = false;
    }
    this.cache.clear();
    this.pendingInvalidations.clear();
    this.latestSeq = 0;
  }
}
