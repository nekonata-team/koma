import { useLayoutEffect, useRef, useState } from "preact/hooks";
import type { DesktopCommandRequest, DesktopWorkspaceSnapshot } from "../../platform/contract.js";
import { hasActiveDialog } from "../overlays/Dialogs.ui.js";

type CommandDispatcher = (req: DesktopCommandRequest) => Promise<void>;

export interface SheetOverlayProps {
  open: boolean;
  snapshot: DesktopWorkspaceSnapshot | null;
  dispatch: CommandDispatcher;
  onClose: (reason: "escape" | "execute") => void;
}

/** Minimal left-edge sheet switcher inspired by LineMenu (line indicator + label only). */
export function SheetOverlay({ open, snapshot, dispatch, onClose }: SheetOverlayProps) {
  const activeIndex = snapshot?.activeSheetIndex ?? 0;
  const sheets = snapshot?.sheets ?? [];
  const [selectedIndex, setSelectedIndex] = useState(activeIndex);
  const selectedRef = useRef<HTMLButtonElement>(null);

  useLayoutEffect(() => {
    setSelectedIndex(activeIndex);
  }, [open, activeIndex]);

  useLayoutEffect(() => {
    if (!open) return;
    selectedRef.current?.scrollIntoView?.({ block: "nearest" });
  }, [open, selectedIndex, sheets.length]);

  useLayoutEffect(() => {
    if (!open || !snapshot) return undefined;
    const onKeyDown = (e: KeyboardEvent) => {
      if (hasActiveDialog()) return;
      const count = snapshot.sheets.length;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose("escape");
        return;
      }
      if (count === 0) return;

      if (e.shiftKey && (e.key === "ArrowDown" || e.key === "J")) {
        e.preventDefault();
        e.stopPropagation();
        setSelectedIndex((prev) => Math.min(count - 1, prev + 1));
        void dispatch({ op: "move-current-sheet", delta: 1 });
        return;
      }
      if (e.shiftKey && (e.key === "ArrowUp" || e.key === "K")) {
        e.preventDefault();
        e.stopPropagation();
        setSelectedIndex((prev) => Math.max(0, prev - 1));
        void dispatch({ op: "move-current-sheet", delta: -1 });
        return;
      }
      if (!e.ctrlKey && !e.metaKey && !e.altKey) {
        if (e.key === "ArrowDown" || e.key === "j") {
          e.preventDefault();
          e.stopPropagation();
          setSelectedIndex((prev) => Math.min(count - 1, prev + 1));
          return;
        }
        if (e.key === "ArrowUp" || e.key === "k") {
          e.preventDefault();
          e.stopPropagation();
          setSelectedIndex((prev) => Math.max(0, prev - 1));
          return;
        }
        if (e.key === "Home") {
          e.preventDefault();
          e.stopPropagation();
          setSelectedIndex(0);
          return;
        }
        if (e.key === "End") {
          e.preventDefault();
          e.stopPropagation();
          setSelectedIndex(count - 1);
          return;
        }
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          e.stopPropagation();
          const idx = Math.max(0, Math.min(selectedIndex, count - 1));
          onClose("execute");
          void dispatch({ op: "switch-sheet", index: idx });
        }
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, snapshot, selectedIndex, dispatch, onClose]);

  const clamped = sheets.length > 0 ? Math.max(0, Math.min(selectedIndex, sheets.length - 1)) : 0;

  return (
    <aside
      id="sheet-overlay"
      aria-label="Sheets"
      aria-hidden={open ? "false" : "true"}
      class={open ? "is-open" : undefined}
    >
      {snapshot ? (
        <div class="sheet-list">
          {sheets.map((sheet, idx) => {
            const isActive = idx === activeIndex;
            const isSelected = idx === clamped;
            const cls = [
              "sheet-line-item",
              isActive ? "is-active" : "",
              isSelected ? "is-selected" : "",
            ]
              .filter(Boolean)
              .join(" ");
            return (
              <button
                key={sheet.id}
                ref={isSelected ? selectedRef : null}
                type="button"
                class={cls}
                data-sheet-id={sheet.id}
                onClick={() => {
                  onClose("execute");
                  void dispatch({ op: "switch-sheet", index: idx });
                }}
              >
                <span class="sheet-line-bar" aria-hidden="true" />
                <span class="sheet-line-label">{sheet.label}</span>
              </button>
            );
          })}
        </div>
      ) : null}
    </aside>
  );
}
