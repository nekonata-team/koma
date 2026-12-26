import type { ComponentChildren } from "preact";
import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import type {
  AuthPromptUI,
  DisplayMediaPromptUI,
  DownloadUI,
  ToastStackUI,
  WebPromptUI,
} from "../../platform/ipc.js";
import type { DesktopConfirmCloseSheet, SheetId } from "../../shared/contract.js";

export function hasActiveDialog(): boolean {
  return document.querySelector('.koma-confirm-backdrop[aria-modal="true"]') !== null;
}

function DialogBackdrop({
  active,
  label,
  onCancel,
  selectInitial = false,
  children,
}: {
  active: boolean;
  label: string;
  onCancel: () => void;
  selectInitial?: boolean;
  children: ComponentChildren;
}) {
  const backdrop = useRef<HTMLDivElement>(null);
  const lastFocused = useRef<HTMLElement>(null);
  const composing = useRef(false);

  useLayoutEffect(() => {
    if (!active) {
      composing.current = false;
      return;
    }
    const previous = lastFocused.current;
    const initial = backdrop.current?.querySelector<HTMLElement>("[data-initial-focus]");
    if (previous && backdrop.current?.contains(previous)) {
      previous.focus({ preventScroll: true });
    } else {
      initial?.focus();
      if (selectInitial && initial instanceof HTMLInputElement) initial.select();
    }
  }, [active, selectInitial]);

  return (
    <div
      ref={backdrop}
      class="koma-confirm-backdrop"
      role="dialog"
      aria-label={label}
      aria-modal={active}
      hidden={!active}
      inert={!active}
      onFocusIn={(e) => {
        if (e.target instanceof HTMLElement) lastFocused.current = e.target;
      }}
      onCompositionStart={() => {
        composing.current = true;
      }}
      onCompositionEnd={() => {
        composing.current = false;
      }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) e.preventDefault();
      }}
      onKeyDown={(e) => {
        if (!active) return;
        if (composing.current || e.isComposing || e.keyCode === 229) {
          if (e.key === "Enter" && e.target instanceof HTMLButtonElement) e.preventDefault();
          return;
        }
        if (e.key === "Escape") {
          e.preventDefault();
          if (!e.repeat) onCancel();
        } else if (e.key === "Enter" && e.repeat) {
          e.preventDefault();
        } else if (e.key === "Tab") {
          const controls = e.currentTarget.querySelectorAll<HTMLElement>(
            "button:enabled, input:enabled",
          );
          const first = controls[0];
          const last = controls[controls.length - 1];
          if (e.target === (e.shiftKey ? first : last)) {
            e.preventDefault();
            (e.shiftKey ? last : first)?.focus();
          }
        }
      }}
    >
      {children}
    </div>
  );
}

export function ConfirmCloseSheetDialog({
  active,
  confirm,
  onCancel,
  onConfirm,
}: {
  active: boolean;
  confirm: DesktopConfirmCloseSheet;
  onCancel: () => void;
  onConfirm: (sheetId: SheetId) => void;
}) {
  const title = `Close sheet "${confirm.label}"?`;

  return (
    <DialogBackdrop active={active} label={title} onCancel={onCancel}>
      <div class="koma-confirm-dialog">
        <div class="koma-confirm-title">{title}</div>
        <div class="koma-confirm-body">
          {`This sheet has ${String(confirm.komaCount)} open Koma${confirm.komaCount === 1 ? "" : "s"}.`}
        </div>
        <div class="koma-confirm-actions">
          <button type="button" class="koma-btn" data-initial-focus onClick={onCancel}>
            Cancel
          </button>
          <button
            type="button"
            class="koma-btn koma-btn-danger"
            onClick={() => onConfirm(confirm.sheetId)}
          >
            Close Sheet
          </button>
        </div>
      </div>
    </DialogBackdrop>
  );
}

export function ShortcutsHelpModal({
  open,
  lines,
  onClose,
}: {
  open: boolean;
  lines: readonly string[];
  onClose: () => void;
}) {
  useEffect(() => {
    if (!open) return undefined;
    const onKeyDown = (e: KeyboardEvent) => {
      if (hasActiveDialog()) return;
      if (e.key === "Escape" || e.key === "?") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      class="shortcuts-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div class="shortcuts-panel">
        {lines.map((line, idx) => {
          if (line.startsWith("# ")) {
            return (
              <div key={`h-${String(idx)}`} class="shortcuts-heading">
                {line.slice(2)}
              </div>
            );
          }
          const [label, chord] = line.split(" = ");
          return (
            <div key={`r-${String(idx)}`} class="shortcuts-row">
              <span>{label ?? line}</span>
              <span class="shortcuts-chord">{chord ?? ""}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function WebPromptModal({ prompt }: { prompt: WebPromptUI }) {
  const input = useRef<HTMLInputElement>(null);
  const finish = (value: string | null) =>
    window.komaDesktop.resolveWebPrompt(prompt.requestId, value);
  const isPrompt = prompt.kind === "prompt";
  const isAlert = prompt.kind === "alert";
  const isBeforeUnload = prompt.kind === "beforeunload";
  const isPermission = prompt.kind === "permission";
  const isExternalUrl = prompt.kind === "external-url";
  const cancelLabel = isBeforeUnload ? "Stay" : isPermission ? "Deny" : "Cancel";
  const okLabel = isBeforeUnload ? "Leave" : isPermission ? "Allow" : isExternalUrl ? "Open" : "OK";
  const okClass = isBeforeUnload ? "koma-btn koma-btn-danger" : "koma-btn koma-btn-primary";
  const focusCancel = isBeforeUnload || isPermission || isExternalUrl;
  return (
    <DialogBackdrop
      active
      label={prompt.kind}
      onCancel={() => finish(null)}
      selectInitial={isPrompt}
    >
      <form
        class="koma-confirm-dialog"
        onSubmit={(e) => {
          e.preventDefault();
          finish(isPrompt ? (input.current?.value ?? "") : "ok");
        }}
      >
        <div class="koma-confirm-title">
          {prompt.origin === "null" ? "Web page" : prompt.origin}
        </div>
        <label class="koma-confirm-body" for={isPrompt ? "web-prompt" : undefined}>
          {prompt.message}
        </label>
        {isPrompt ? (
          <input
            id="web-prompt"
            class="koma-auth-input"
            ref={input}
            data-initial-focus
            defaultValue={prompt.initial}
          />
        ) : null}
        <div class="koma-confirm-actions">
          {!isAlert ? (
            <button
              type="button"
              class="koma-btn"
              data-initial-focus={focusCancel || undefined}
              onClick={() => finish(null)}
            >
              {cancelLabel}
            </button>
          ) : null}
          <button
            type="submit"
            class={okClass}
            data-initial-focus={(!isPrompt && !focusCancel) || undefined}
          >
            {okLabel}
          </button>
        </div>
      </form>
    </DialogBackdrop>
  );
}

function ToastDismiss({ id }: { id: string }) {
  return (
    <button
      class="koma-btn"
      aria-label="Dismiss"
      onClick={() => window.komaDesktop.toastAction(id, "dismiss")}
    >
      ×
    </button>
  );
}

function DownloadRow({ item }: { item: DownloadUI }) {
  const active = item.state === "progressing";
  const saved = item.state === "completed";
  const label = active
    ? "Downloading…"
    : saved
      ? "Saved"
      : item.state === "cancelled"
        ? "Canceled"
        : "Failed";
  return (
    <div class="toast-card download-row">
      <div class="download-info">
        <span>
          {label} · <bdi>{item.filename}</bdi>
        </span>
        {active && (
          <progress
            aria-label={`Download progress: ${item.filename}`}
            max={item.totalBytes > 0 ? item.totalBytes : undefined}
            value={item.totalBytes > 0 ? item.receivedBytes : undefined}
          />
        )}
      </div>
      {(active || saved) && (
        <button
          class="koma-btn"
          onClick={() => window.komaDesktop.toastAction(item.id, active ? "cancel" : "reveal")}
        >
          {active ? "Cancel" : "Show in folder"}
        </button>
      )}
      {!active && <ToastDismiss id={item.id} />}
    </div>
  );
}

export function Toaster({
  onOpen,
  onSizeChange,
}: {
  onOpen: (notificationId: string) => void;
  onSizeChange: (width: number, height: number) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [stack, setStack] = useState<ToastStackUI>({ visible: [], waiting: 0 });
  useEffect(() => window.komaDesktop.onToastStack(setStack), []);
  const visible = stack.visible.length > 0;

  useEffect(() => {
    const el = ref.current;
    if (!el) return undefined;
    const report = () => {
      if (!visible) {
        onSizeChange(0, 0);
      } else {
        onSizeChange(el.offsetWidth + 14, el.offsetHeight + 14);
      }
    };
    report();
    const observer = new ResizeObserver(report);
    observer.observe(el);
    return () => observer.disconnect();
  }, [visible, onSizeChange]);

  return (
    <div id="toaster" ref={ref} hidden={!visible}>
      {stack.visible.map((toast) => {
        if (toast.kind === "download") return <DownloadRow key={toast.id} item={toast} />;
        return (
          <div class="toast-card notification-toast" key={toast.id}>
            <span>{toast.message}</span>
            {toast.kind === "notification" && (
              <button
                class="koma-btn"
                onClick={() => {
                  window.komaDesktop.toastAction(toast.id, "dismiss");
                  onOpen(toast.notificationId);
                }}
              >
                Open
              </button>
            )}
            <ToastDismiss id={toast.id} />
          </div>
        );
      })}
      {stack.waiting > 0 && <div class="toast-card">{stack.waiting} waiting</div>}
    </div>
  );
}

export function AuthPromptModal({
  active,
  prompt,
  onSubmit,
  onCancel,
}: {
  active: boolean;
  prompt: AuthPromptUI;
  onSubmit: (requestId: number, username: string, password: string) => void;
  onCancel: (requestId: number) => void;
}) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const target = prompt.port > 0 ? `${prompt.host}:${String(prompt.port)}` : prompt.host;
  const kindLabel = prompt.isProxy ? "Proxy Authentication" : "Authentication Required";

  return (
    <DialogBackdrop active={active} label={kindLabel} onCancel={() => onCancel(prompt.requestId)}>
      <form
        class="koma-confirm-dialog"
        onSubmit={(e) => {
          e.preventDefault();
          onSubmit(prompt.requestId, username, password);
        }}
      >
        <div class="koma-confirm-title">{kindLabel}</div>
        <div class="koma-confirm-body">{prompt.realm ? `${target} (${prompt.realm})` : target}</div>
        <input
          data-initial-focus
          type="text"
          class="koma-auth-input"
          placeholder="Username"
          value={username}
          onInput={(e) => setUsername(e.currentTarget.value)}
        />
        <input
          type="password"
          class="koma-auth-input"
          placeholder="Password"
          value={password}
          onInput={(e) => setPassword(e.currentTarget.value)}
        />
        <div class="koma-confirm-actions">
          <button type="button" class="koma-btn" onClick={() => onCancel(prompt.requestId)}>
            Cancel
          </button>
          <button type="submit" class="koma-btn koma-btn-primary">
            Sign In
          </button>
        </div>
      </form>
    </DialogBackdrop>
  );
}

export function DisplayMediaPromptModal({
  active,
  prompt,
  onSelect,
  onCancel,
}: {
  active: boolean;
  prompt: DisplayMediaPromptUI;
  onSelect: (requestId: number, sourceId: string, shareAudio: boolean) => void;
  onCancel: (requestId: number) => void;
}) {
  const [selectedId, setSelectedId] = useState(prompt.sources[0]?.id ?? "");
  const [shareAudio, setShareAudio] = useState(prompt.audioRequested);

  return (
    <DialogBackdrop
      active={active}
      label="Share screen"
      onCancel={() => onCancel(prompt.requestId)}
    >
      <div class="koma-confirm-dialog koma-media-dialog">
        <div class="koma-confirm-title">Share your screen</div>
        <div class="koma-confirm-body">
          {`${prompt.origin || "This site"} requests screen sharing.`}
        </div>
        {prompt.sources.length === 0 ? (
          <div class="list-overlay-empty">No screens or windows available</div>
        ) : (
          <div class="koma-media-grid">
            {prompt.sources.map((src) => (
              <button
                key={src.id}
                type="button"
                class={src.id === selectedId ? "koma-media-item is-selected" : "koma-media-item"}
                onClick={() => setSelectedId(src.id)}
              >
                {src.thumbnailDataUrl ? (
                  <img class="koma-media-thumb" src={src.thumbnailDataUrl} alt="" />
                ) : null}
                <span class="koma-media-name">{src.name}</span>
              </button>
            ))}
          </div>
        )}
        {prompt.audioRequested && (
          <label class="koma-media-audio">
            <input
              type="checkbox"
              checked={shareAudio}
              onChange={(e) => setShareAudio(e.currentTarget.checked)}
            />
            Share system audio
          </label>
        )}
        <div class="koma-confirm-actions">
          <button
            type="button"
            class="koma-btn"
            data-initial-focus
            onClick={() => onCancel(prompt.requestId)}
          >
            Cancel
          </button>
          <button
            type="button"
            class="koma-btn koma-btn-primary"
            disabled={!selectedId}
            onClick={() => onSelect(prompt.requestId, selectedId, shareAudio)}
          >
            Share
          </button>
        </div>
      </div>
    </DialogBackdrop>
  );
}
