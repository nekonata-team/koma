import type {
  OverviewCapturedSnapshot,
  OverviewPrepareResult,
  OverviewVisibilityResult,
} from "../../shared/contract.js";

export type OverviewInvalidationReason = "navigation" | "spa-navigation" | "disposed";

interface CacheEntry {
  dataUrl: string | null;
  revision: number;
  invalidatedReason?: OverviewInvalidationReason;
}

class OverviewSnapshotCache {
  private readonly entries = new Map<string, CacheEntry>();
  private readonly revisions = new Map<string, number>();

  getRevision(komaId: string): number {
    return this.revisions.get(komaId) ?? 0;
  }

  get(komaId: string): { dataUrl: string | null; revision: number } | undefined {
    const entry = this.entries.get(komaId);
    if (!entry) {
      return undefined;
    }
    return { dataUrl: entry.dataUrl, revision: entry.revision };
  }

  set(komaId: string, revision: number, dataUrl: string | null): boolean {
    const currentRevision = this.getRevision(komaId);
    if (revision !== currentRevision) {
      return false;
    }
    this.entries.set(komaId, { dataUrl, revision });
    return true;
  }

  invalidate(komaId: string, reason: OverviewInvalidationReason): number {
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
  isViewVisible: (komaId: string) => boolean;
  captureView: (komaId: string) => Promise<string | null>;
  setNativeViewsHidden: (hidden: boolean) => void;
}

export class OverviewCaptureCoordinator {
  private readonly cache = new OverviewSnapshotCache();
  private readonly isViewVisible: (komaId: string) => boolean;
  private readonly captureView: (komaId: string) => Promise<string | null>;
  private readonly setNativeViewsHidden: (hidden: boolean) => void;
  private readonly pendingInvalidations = new Set<string>();
  private latestSeq = 0;
  private nativeHidden = false;

  constructor(options: OverviewCaptureCoordinatorOptions) {
    this.isViewVisible = options.isViewVisible;
    this.captureView = options.captureView;
    this.setNativeViewsHidden = options.setNativeViewsHidden;
  }

  invalidate(komaId: string, reason: OverviewInvalidationReason): void {
    this.cache.invalidate(komaId, reason);
    this.pendingInvalidations.add(komaId);
  }

  getCachedSnapshot(komaId: string): { dataUrl: string | null; revision: number } | undefined {
    return this.cache.get(komaId);
  }

  isNativeHidden(): boolean {
    return this.nativeHidden;
  }

  async prepareOverview(
    visibleKomaIds: readonly string[],
    transitionSeq: number,
  ): Promise<OverviewPrepareResult> {
    if (transitionSeq > this.latestSeq) {
      this.latestSeq = transitionSeq;
    }

    const snapshots: Record<string, OverviewCapturedSnapshot> = {};
    const invalidatedIds = new Set<string>(this.pendingInvalidations);
    this.pendingInvalidations.clear();

    const uniqueIds = [...new Set(visibleKomaIds)];
    await Promise.all(
      uniqueIds.map(async (komaId) => {
        // Only capture komas that are actually visible in the active sheet viewport.
        // Hidden/offscreen/unvisited komas must never be captured (avoids surface errors).
        if (!this.isViewVisible(komaId)) return;

        const revBefore = this.cache.getRevision(komaId);
        try {
          const dataUrl = await this.captureView(komaId);
          const revAfter = this.cache.getRevision(komaId);
          if (revAfter !== revBefore) {
            invalidatedIds.add(komaId);
            snapshots[komaId] = {
              komaId,
              dataUrl: null,
              revision: revAfter,
            };
            return;
          }
          this.cache.set(komaId, revBefore, dataUrl);
          snapshots[komaId] = {
            komaId,
            dataUrl,
            revision: revBefore,
          };
        } catch (err: unknown) {
          const message = err instanceof Error ? err.message : String(err);
          snapshots[komaId] = {
            komaId,
            dataUrl: null,
            revision: this.cache.getRevision(komaId),
            error: message,
          };
        }
      }),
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
