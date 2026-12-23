import { useEffect, useRef, useState } from "preact/hooks";
import type { AuthPromptUI, DisplayMediaPromptUI } from "../../platform/ipc.js";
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

export function Toaster({
  message,
  onSizeChange,
}: {
  message: string | null;
  onSizeChange: (width: number, height: number) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el) return undefined;
    const report = () => {
      if (!message) {
        onSizeChange(0, 0);
      } else {
        onSizeChange(el.offsetWidth + 14, el.offsetHeight + 14);
      }
    };
    report();
    const observer = new ResizeObserver(report);
    observer.observe(el);
    return () => observer.disconnect();
  }, [message, onSizeChange]);

  return (
    <div id="toaster" ref={ref} hidden={!message}>
      {message ?? ""}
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
