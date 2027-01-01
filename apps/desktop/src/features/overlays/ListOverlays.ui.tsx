import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef, useState } from "preact/hooks";
import { hasActiveDialog } from "./Dialogs.ui.js";
import type { DesktopCommandRequest, DesktopWorkspaceSnapshot } from "../../platform/contract.js";
import { keyEventToChord } from "../workspace/input-router.shared.js";

interface OverlayShellProps {
  id: string;
  label: string;
  title: string;
  open: boolean;
  headerActions?: ComponentChildren;
  onClose: (reason: "escape" | "execute") => void;
  children: ComponentChildren;
}

function OverlayShell({
  id,
  label,
  title,
  open,
  headerActions,
  onClose,
  children,
}: OverlayShellProps) {
  return (
    <div
      id={id}
      class={open ? "modal-backdrop is-open" : "modal-backdrop"}
      aria-label={label}
      aria-hidden={open ? "false" : "true"}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose("escape");
      }}
    >
      <div class="list-overlay-card">
        <div class="list-overlay-header">
          <span class="list-overlay-title">{title}</span>
          <div class="list-overlay-actions">{headerActions}</div>
        </div>
        <div class="list-overlay-items">{children}</div>
      </div>
    </div>
  );
}

function resolveToggleChords(
  snapshot: DesktopWorkspaceSnapshot | null,
  action: "drawer" | "notifications" | "status",
  fallback: string,
): Set<string> {
  const bindings = snapshot?.config.komaShortcuts;
  if (!bindings) return new Set([fallback]);
  const chords = bindings.filter((b) => b.action === action).map((b) => b.chord);
  return new Set(chords);
}

function useListOverlayKeys(
  open: boolean,
  toggleChords: ReadonlySet<string>,
  count: number,
  onClose: ListOverlayProps["onClose"],
  onKey: (e: KeyboardEvent, selectedIndex: number) => void,
) {
  const [selected, setSelected] = useState(0);
  const selectedRow = useRef<HTMLDivElement>(null);
  const last = Math.max(0, count - 1);
  const clamped = Math.min(selected, last);
  useLayoutEffect(() => {
    if (!open) return;
    selectedRow.current?.scrollIntoView({ block: "nearest" });
  }, [open, clamped, count]);

  useLayoutEffect(() => {
    if (!open) {
      setSelected(0);
      return undefined;
    }
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || hasActiveDialog()) return;
      const chord = keyEventToChord(e);
      if (e.key === "Escape" || (chord !== null && toggleChords.has(chord))) {
        e.preventDefault();
        e.stopPropagation();
        onClose("escape");
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
      e.stopPropagation();
      if (e.key === "ArrowDown" || e.key === "j") {
        e.preventDefault();
        setSelected((index) => Math.min(index + 1, last));
      } else if (e.key === "ArrowUp" || e.key === "k") {
        e.preventDefault();
        setSelected((index) => Math.max(0, Math.min(index, last) - 1));
      } else {
        onKey(e, clamped);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, toggleChords, last, clamped, onClose, onKey]);
  return { clamped, selectedRow };
}

interface ListOverlayProps {
  open: boolean;
  snapshot: DesktopWorkspaceSnapshot | null;
  dispatch: (req: DesktopCommandRequest) => Promise<void>;
  onClose: (reason: "escape" | "execute") => void;
}

export function DrawerOverlay({ open, snapshot, dispatch, onClose }: ListOverlayProps) {
  const items = snapshot?.drawer ?? [];
  const toggleChords = resolveToggleChords(snapshot, "drawer", "tab");
  const { clamped, selectedRow } = useListOverlayKeys(
    open,
    toggleChords,
    items.length,
    onClose,
    (e, idx) => {
      const item = items[idx];
      if (e.key === "Enter" && item) {
        e.preventDefault();
        onClose("execute");
        void dispatch({ op: "place-drawer-item", komaId: item.id });
      } else if ((e.key === "x" || e.key === "d" || e.key === "Delete") && item) {
        e.preventDefault();
        void dispatch({ op: "discard-drawer-item", komaId: item.id });
      } else if (e.key === "u") {
        e.preventDefault();
        void dispatch({ op: "restore-drawer-item" });
      }
    },
  );

  return (
    <OverlayShell
      id="drawer-overlay"
      label="Drawer"
      title="Drawer"
      open={open}
      onClose={onClose}
      headerActions={
        <button
          type="button"
          class="koma-btn"
          onClick={() => void dispatch({ op: "restore-drawer-item" })}
        >
          Restore
        </button>
      }
    >
      {items.length === 0 ? (
        <div class="list-overlay-empty">Drawer is empty</div>
      ) : (
        items.map((item, idx) => (
          <div
            key={item.id}
            ref={idx === clamped ? selectedRow : null}
            class={idx === clamped ? "list-overlay-row is-selected" : "list-overlay-row"}
          >
            <button
              type="button"
              class="list-overlay-row-main"
              onClick={() => {
                onClose("execute");
                void dispatch({ op: "place-drawer-item", komaId: item.id });
              }}
            >
              <span class="list-overlay-primary">{`[${item.kind}] ${item.label}`}</span>
              <span class="list-overlay-secondary">{item.detail || item.id}</span>
            </button>
            <button
              type="button"
              class="koma-icon-btn"
              title="Discard"
              onClick={() => void dispatch({ op: "discard-drawer-item", komaId: item.id })}
            >
              ×
            </button>
          </div>
        ))
      )}
    </OverlayShell>
  );
}

const timeFormatter = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});
const dateTimeFormatter = new Intl.DateTimeFormat(undefined, {
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});

function formatTimestamp(ms: number, now = new Date()): string {
  const date = new Date(ms);
  const isToday =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  return (isToday ? timeFormatter : dateTimeFormatter).format(date);
}

export function NotificationsOverlay({ open, snapshot, dispatch, onClose }: ListOverlayProps) {
  const items = snapshot?.notifications ?? [];
  const toggleChords = resolveToggleChords(snapshot, "notifications", "m");
  const { clamped, selectedRow } = useListOverlayKeys(
    open,
    toggleChords,
    items.length,
    onClose,
    (e, idx) => {
      const entry = items[idx];
      if (e.key === "Enter" && entry) {
        e.preventDefault();
        onClose("execute");
        void dispatch({ op: "focus-notification-source", notificationId: entry.id });
      } else if (e.key === "r" && entry) {
        e.preventDefault();
        void dispatch({
          op: "mark-notification-read",
          notificationId: entry.id,
          unread: !entry.unread,
        });
      }
    },
  );

  return (
    <OverlayShell
      id="notifications-overlay"
      label="Notifications"
      title="Notifications"
      open={open}
      onClose={onClose}
    >
      {items.length === 0 ? (
        <div class="list-overlay-empty">No notifications</div>
      ) : (
        items.map((entry, idx) => {
          const mark = entry.unread ? "● " : "";
          const primaryText = entry.body
            ? `${mark}${entry.title} — ${entry.body}`
            : `${mark}${entry.title}`;
          const secondaryText = entry.sourceExists
            ? (entry.sourceContext ?? entry.komaId)
            : `[Closed] ${entry.komaId}`;
          const timeText = formatTimestamp(entry.createdAtMs);
          return (
            <div
              key={entry.id}
              ref={idx === clamped ? selectedRow : null}
              class={idx === clamped ? "list-overlay-row is-selected" : "list-overlay-row"}
            >
              <button
                type="button"
                class="list-overlay-row-main"
                onClick={() => {
                  onClose("execute");
                  void dispatch({ op: "focus-notification-source", notificationId: entry.id });
                }}
              >
                <span class="list-overlay-heading">
                  <span class="list-overlay-primary">{primaryText}</span>
                  <span class="list-overlay-time">{timeText}</span>
                </span>
                <span class="list-overlay-secondary">{secondaryText}</span>
              </button>
              <button
                type="button"
                class="koma-icon-btn"
                title={entry.unread ? "Mark read" : "Mark unread"}
                onClick={() =>
                  void dispatch({
                    op: "mark-notification-read",
                    notificationId: entry.id,
                    unread: !entry.unread,
                  })
                }
              >
                {entry.unread ? "✓" : "●"}
              </button>
            </div>
          );
        })
      )}
    </OverlayShell>
  );
}

const statusNotes = {
  none: "",
  permission: "permission requested",
  question: "waiting for answer",
  auth: "authentication required",
};

export function StatusOverlay({ open, snapshot, dispatch, onClose }: ListOverlayProps) {
  const items = snapshot?.statuses ?? [];
  const toggleChords = resolveToggleChords(snapshot, "status", "g");
  const { clamped, selectedRow } = useListOverlayKeys(
    open,
    toggleChords,
    items.length,
    onClose,
    (e, idx) => {
      const st = items[idx];
      if (e.key === "Enter" && st) {
        e.preventDefault();
        onClose("execute");
        void dispatch({ op: "focus-status-source", komaId: st.komaId });
      }
    },
  );

  return (
    <OverlayShell id="status-overlay" label="Status" title="Status" open={open} onClose={onClose}>
      {items.length === 0 ? (
        <div class="list-overlay-empty">No active program statuses</div>
      ) : (
        items.map((st, idx) => {
          const koma = snapshot?.sheets
            .find((sheet) => sheet.id === st.sheetId)
            ?.komas.find((k) => k.id === st.komaId);
          const note = st.message || st.title || statusNotes[st.kind];
          const description = [koma?.headerSecondary, note].filter(Boolean).join(" · ");
          const progressSuffix = st.progress !== undefined ? ` ${String(st.progress)}%` : "";
          return (
            <div
              key={`${st.komaId}:${st.id}`}
              ref={idx === clamped ? selectedRow : null}
              class={idx === clamped ? "list-overlay-row is-selected" : "list-overlay-row"}
            >
              <button
                type="button"
                class="list-overlay-row-main"
                onClick={() => {
                  onClose("execute");
                  void dispatch({ op: "focus-status-source", komaId: st.komaId });
                }}
              >
                <span class="status-heading">
                  <span class="status-dot" data-state={st.state} />
                  <span class="list-overlay-primary">
                    {koma?.headerPrimary || st.komaLabel || st.app}
                  </span>
                  <span class="status-state">
                    {st.state}
                    {progressSuffix}
                  </span>
                  <span class="status-heading-meta">
                    <span class="list-overlay-secondary">{st.sheetLabel}</span>
                    <span class="list-overlay-time">{formatTimestamp(st.updatedAtMs)}</span>
                  </span>
                </span>
                {description && <span class="list-overlay-secondary">{description}</span>}
              </button>
            </div>
          );
        })
      )}
    </OverlayShell>
  );
}
