import { useEffect, useRef, useState } from "preact/hooks";
import type {
  AuthPromptUI,
  DisplayMediaPromptUI,
  DownloadUI,
  ToastStackUI,
  WebPromptUI,
} from "../../platform/ipc.js";
import type { DesktopConfirmCloseSheet } from "../../shared/contract.js";

export function ConfirmCloseSheetDialog({
  confirm,
  onCancel,
  onConfirm,
}: {
  confirm: DesktopConfirmCloseSheet | null;
  onCancel: () => void;
  onConfirm: (sheetId: string) => void;
}) {
  const confirmBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!confirm) return undefined;
    confirmBtnRef.current?.focus();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel();
      } else if (e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        onConfirm(confirm.sheetId);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [confirm, onCancel, onConfirm]);

  if (!confirm) return null;

  return (
    <div class="koma-confirm-backdrop" role="dialog" aria-modal="true">
      <div class="koma-confirm-dialog">
        <div class="koma-confirm-title">{`Close sheet "${confirm.label}"?`}</div>
        <div class="koma-confirm-body">
          {`This sheet has ${String(confirm.komaCount)} open Koma${confirm.komaCount === 1 ? "" : "s"}.`}
        </div>
        <div class="koma-confirm-actions">
          <button type="button" class="koma-btn" onClick={onCancel}>
            Cancel
          </button>
          <button
            ref={confirmBtnRef}
            type="button"
            class="koma-btn koma-btn-danger"
            onClick={() => onConfirm(confirm.sheetId)}
          >
            Close Sheet
          </button>
        </div>
      </div>
    </div>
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
  const cancelBtn = useRef<HTMLButtonElement>(null);
  const okBtn = useRef<HTMLButtonElement>(null);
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
  useEffect(() => {
    if (isPrompt) {
      input.current?.focus();
      input.current?.select();
    } else if (isBeforeUnload || isPermission || isExternalUrl) {
      cancelBtn.current?.focus();
    } else {
      okBtn.current?.focus();
    }
  }, [isPrompt, isBeforeUnload, isPermission, isExternalUrl]);
  return (
    <div class="koma-confirm-backdrop" role="dialog" aria-modal="true" aria-label={prompt.kind}>
      <form
        class="koma-confirm-dialog"
        onSubmit={(e) => {
          e.preventDefault();
          finish(isPrompt ? (input.current?.value ?? "") : "ok");
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape" && !e.isComposing) {
            e.preventDefault();
            finish(null);
          }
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
            defaultValue={prompt.initial}
          />
        ) : null}
        <div class="koma-confirm-actions">
          {!isAlert ? (
            <button ref={cancelBtn} type="button" class="koma-btn" onClick={() => finish(null)}>
              {cancelLabel}
            </button>
          ) : null}
          <button ref={okBtn} type="submit" class={okClass}>
            {okLabel}
          </button>
        </div>
      </form>
    </div>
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
  prompt,
  onSubmit,
  onCancel,
}: {
  prompt: AuthPromptUI | null;
  onSubmit: (requestId: number, username: string, password: string) => void;
  onCancel: (requestId: number) => void;
}) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const userRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!prompt) return undefined;
    setUsername("");
    setPassword("");
    queueMicrotask(() => userRef.current?.focus());
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel(prompt.requestId);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [prompt, onCancel]);

  if (!prompt) return null;

  const target = prompt.port > 0 ? `${prompt.host}:${String(prompt.port)}` : prompt.host;
  const kindLabel = prompt.isProxy ? "Proxy Authentication" : "Authentication Required";

  return (
    <div class="koma-confirm-backdrop" role="dialog" aria-modal="true" aria-label={kindLabel}>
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
          ref={userRef}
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
    </div>
  );
}

export function DisplayMediaPromptModal({
  prompt,
  onSelect,
  onCancel,
}: {
  prompt: DisplayMediaPromptUI | null;
  onSelect: (requestId: number, sourceId: string, shareAudio: boolean) => void;
  onCancel: (requestId: number) => void;
}) {
  const [selectedId, setSelectedId] = useState("");
  const [shareAudio, setShareAudio] = useState(false);

  useEffect(() => {
    if (!prompt) return undefined;
    setSelectedId(prompt.sources[0]?.id ?? "");
    setShareAudio(prompt.audioRequested);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCancel(prompt.requestId);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [prompt, onCancel]);

  if (!prompt) return null;

  return (
    <div class="koma-confirm-backdrop" role="dialog" aria-modal="true" aria-label="Share screen">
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
          <button type="button" class="koma-btn" onClick={() => onCancel(prompt.requestId)}>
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
    </div>
  );
}
