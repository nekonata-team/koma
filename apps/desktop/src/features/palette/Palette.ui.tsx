import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import {
  KomaId,
  type DesktopCommandRequest,
  type DesktopPaletteCandidate,
  type KomaDesktopApi,
  type SheetId,
} from "../../shared/contract.js";
import { hasActiveDialog } from "../overlays/Dialogs.ui.js";
import type { OverlayKind } from "../workspace/input-router.shared.js";

export type PalettePromptMode =
  | "search"
  | "new-sheet"
  | "new-profile"
  | "switch-profile"
  | "edit-url"
  | "open-url"
  | "new-url"
  | "rename-koma"
  | "rename-sheet"
  | "save-preset";

export interface PalettePromptContext {
  focusedKomaId?: KomaId | undefined;
  focusedKomaKind?: "terminal" | "web" | undefined;
  focusedKomaLabel?: string | undefined;
  focusedWebUrl?: string | undefined;
  activeSheetId?: SheetId | undefined;
  activeSheetLabel?: string | undefined;
}

export interface PalettePromptRequest {
  mode: Exclude<PalettePromptMode, "search">;
  initialValue: string;
  seq: number;
}

export interface PaletteProps {
  open: boolean;
  promptRequest: PalettePromptRequest | null;
  bridge: Pick<KomaDesktopApi, "paletteCandidates" | "openPrivateWorkspace" | "openProfile">;
  dispatch: (req: DesktopCommandRequest) => Promise<void>;
  onClose: (reason: "escape" | "execute") => void;
  onOpenOverlay: (overlay: Exclude<OverlayKind, "none" | "palette">) => void;
  onCenterFocused: () => void;
  getPromptContext: () => PalettePromptContext;
  onToast: (message: string) => void;
}

const promptPlaceholders: Record<PalettePromptMode, string> = {
  search: "URL, search, :terminal [path], :run [cmd], or > command",
  "new-sheet": "Sheet name (optional)",
  "new-profile": "New profile name",
  "switch-profile": "Filter or enter profile name",
  "edit-url": "Enter URL or search query",
  "open-url": "Enter URL or search query",
  "new-url": "Enter URL or search query for new Koma",
  "rename-koma": "New Koma name",
  "rename-sheet": "New Sheet name",
  "save-preset": "Sheet preset name",
};

const promptTitles: Record<PalettePromptMode, string> = {
  search: "Palette",
  "new-sheet": "New Sheet",
  "new-profile": "New Profile",
  "switch-profile": "Switch Profile",
  "edit-url": "Edit URL",
  "open-url": "Open URL",
  "new-url": "Open in New Koma",
  "rename-koma": "Rename Koma",
  "rename-sheet": "Rename Sheet",
  "save-preset": "Save Preset",
};

export function Palette({
  open,
  promptRequest,
  bridge,
  dispatch,
  onClose,
  onOpenOverlay,
  onCenterFocused,
  getPromptContext,
  onToast,
}: PaletteProps) {
  const [promptMode, setPromptMode] = useState<PalettePromptMode>("search");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<DesktopPaletteCandidate[]>([]);
  const [selected, setSelected] = useState(0);

  const inputRef = useRef<HTMLInputElement>(null);
  const selectedItemRef = useRef<HTMLLIElement>(null);
  const composingRef = useRef(false);
  const inFlightRef = useRef(false);
  const querySeqRef = useRef(0);
  const pendingQueryRef = useRef<Promise<void>>(Promise.resolve());
  const openRef = useRef(open);
  openRef.current = open;
  const itemsRef = useRef<DesktopPaletteCandidate[]>(items);
  itemsRef.current = items;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const promptModeRef = useRef<PalettePromptMode>(promptMode);
  promptModeRef.current = promptMode;

  const updatePromptMode = useCallback((next: PalettePromptMode) => {
    promptModeRef.current = next;
    setPromptMode(next);
  }, []);

  const loadCandidates = useCallback(
    async (nextQuery: string, mode: PalettePromptMode) => {
      const seq = ++querySeqRef.current;
      const profiles = mode === "switch-profile";
      if (mode !== "search" && !profiles) return;
      if (profiles) {
        itemsRef.current = [];
        setItems([]);
      }
      try {
        const next = await bridge.paletteCandidates(nextQuery, profiles);
        if (seq !== querySeqRef.current || !openRef.current) return;
        itemsRef.current = next;
        selectedRef.current = 0;
        setItems(next);
        setSelected(0);
      } catch (err: unknown) {
        onToast(err instanceof Error ? err.message : String(err));
      }
    },
    [bridge, onToast],
  );

  const refreshCandidates = useCallback(
    (nextQuery: string, mode: PalettePromptMode) => {
      const p = loadCandidates(nextQuery, mode);
      pendingQueryRef.current = p;
      return p;
    },
    [loadCandidates],
  );

  const enterPromptMode = useCallback(
    (mode: Exclude<PalettePromptMode, "search">, initialValue = "") => {
      updatePromptMode(mode);
      setQuery(initialValue);
      itemsRef.current = [];
      selectedRef.current = 0;
      setItems([]);
      setSelected(0);
      querySeqRef.current += 1;
      if (mode === "switch-profile") {
        void refreshCandidates(initialValue, mode);
      }
      queueMicrotask(() => {
        inputRef.current?.focus();
        inputRef.current?.select();
      });
    },
    [refreshCandidates, updatePromptMode],
  );

  useLayoutEffect(() => {
    if (!open) {
      composingRef.current = false;
      updatePromptMode("search");
      inputRef.current?.blur();
      return;
    }
    composingRef.current = false;
    if (promptRequest) {
      enterPromptMode(promptRequest.mode, promptRequest.initialValue);
      return;
    }
    updatePromptMode("search");
    setQuery("");
    void refreshCandidates("", "search");
    queueMicrotask(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    });
  }, [open, promptRequest, enterPromptMode, refreshCandidates, updatePromptMode]);

  useEffect(() => {
    selectedItemRef.current?.scrollIntoView?.({ block: "nearest" });
  }, [selected, items]);

  const executeRunCommand = useCallback(
    async (cmdId: string): Promise<boolean> => {
      switch (cmdId) {
        case "toggle-overview":
          await dispatch({ op: "toggle-overview" });
          return true;
        case "create-terminal":
          await dispatch({ op: "create-koma", kind: "terminal" });
          return true;
        case "duplicate-focused-koma":
          await dispatch({ op: "duplicate-focused-koma" });
          return true;
        case "open-private-workspace": {
          const seq = querySeqRef.current;
          const error = await bridge.openPrivateWorkspace();
          if (error) onToast(error);
          return !error && seq === querySeqRef.current;
        }
        case "new-profile":
        case "switch-profile":
          enterPromptMode(cmdId);
          return false;
        case "new-sheet":
        case "open-new-sheet-prompt":
          enterPromptMode("new-sheet");
          return false;
        case "edit-focused-url": {
          const ctx = getPromptContext();
          if (ctx.focusedKomaKind !== "web") {
            onToast("Focus a Web Koma to edit its URL");
            return true;
          }
          enterPromptMode("edit-url", ctx.focusedWebUrl ?? "");
          return false;
        }
        case "rename-focused-koma": {
          const ctx = getPromptContext();
          if (!ctx.focusedKomaId) {
            onToast("No focused Koma to rename");
            return true;
          }
          enterPromptMode("rename-koma", ctx.focusedKomaLabel ?? "");
          return false;
        }
        case "rename-current-sheet": {
          const ctx = getPromptContext();
          enterPromptMode("rename-sheet", ctx.activeSheetLabel ?? "");
          return false;
        }
        case "open-save-sheet-preset-prompt":
          enterPromptMode("save-preset");
          return false;
        case "close-current-sheet":
          await dispatch({ op: "request-close-current-sheet" });
          return true;
        case "move-sheet-up":
          await dispatch({ op: "move-current-sheet", delta: -1 });
          return true;
        case "move-sheet-down":
          await dispatch({ op: "move-current-sheet", delta: 1 });
          return true;
        case "reload-config":
        case "close-focused-koma":
        case "reopen-closed-koma":
        case "cycle-width-preset":
        case "toggle-maximize-focused-koma":
        case "reload-focused-web":
        case "history-back-focused-web":
        case "history-forward-focused-web":
        case "open-devtools":
        case "toggle-vimium":
        case "install-koma-skill":
        case "show-default-browser":
        case "set-default-browser":
        case "screenshot-focused-koma":
        case "copy-focused-koma-screenshot":
        case "copy-focused-koma-id":
        case "copy-current-sheet-id":
          await dispatch({ op: cmdId });
          return true;
        case "center-focused-koma":
          onCenterFocused();
          return true;
        case "toggle-shortcuts":
          onOpenOverlay("shortcuts");
          return false;
        case "toggle-drawer":
          onOpenOverlay("drawer");
          return false;
        case "toggle-notifications":
          onOpenOverlay("notifications");
          return false;
        case "toggle-status":
          onOpenOverlay("status");
          return false;
        case "toggle-sheet-menu":
          onOpenOverlay("sheet-overlay");
          return false;
        case "toggle-mode":
          await dispatch({ op: "toggle-input-mode" });
          return true;
        default:
          onToast(`Command not available in desktop UI yet: ${cmdId}`);
          return true;
      }
    },
    [bridge, dispatch, enterPromptMode, getPromptContext, onCenterFocused, onOpenOverlay, onToast],
  );

  const executeSelected = useCallback(
    async (explicitIndex?: number) => {
      if (!openRef.current || inFlightRef.current || composingRef.current) return;
      const seq = querySeqRef.current;
      await pendingQueryRef.current;
      if (!openRef.current || inFlightRef.current || seq !== querySeqRef.current) return;

      const idx = explicitIndex ?? selectedRef.current;
      const currentItems = itemsRef.current;
      const activeMode = promptModeRef.current;
      const rawValue = inputRef.current?.value ?? query;

      if (activeMode !== "search") {
        inFlightRef.current = true;
        try {
          const value = rawValue.trim();
          const ctx = getPromptContext();
          switch (activeMode) {
            case "new-profile":
            case "switch-profile": {
              const id = currentItems[idx]?.payload ?? value;
              if (!id) return;
              const error = await bridge.openProfile(id, activeMode === "new-profile");
              if (error) {
                onToast(error);
                return;
              }
              if (seq !== querySeqRef.current) return;
              break;
            }
            case "new-sheet":
              await dispatch(value ? { op: "add-named-sheet", label: value } : { op: "add-sheet" });
              break;
            case "edit-url":
            case "open-url":
              if (value) await dispatch({ op: "navigate-focused-web", target: value });
              break;
            case "new-url":
              if (value) await dispatch({ op: "palette-open", target: value });
              break;
            case "rename-koma":
              if (value && ctx.focusedKomaId) {
                await dispatch({ op: "rename-koma", komaId: ctx.focusedKomaId, name: value });
              }
              break;
            case "rename-sheet":
              if (value && ctx.activeSheetId) {
                await dispatch({ op: "rename-sheet", sheetId: ctx.activeSheetId, name: value });
              }
              break;
            case "save-preset":
              if (value) await dispatch({ op: "save-sheet-preset", name: value });
              break;
          }
          onClose("execute");
        } catch (err: unknown) {
          onToast(err instanceof Error ? err.message : String(err));
        } finally {
          inFlightRef.current = false;
        }
        return;
      }

      const candidate = currentItems[idx];
      if (!candidate) {
        const trimmed = rawValue.trim();
        if (!trimmed) return;
        inFlightRef.current = true;
        try {
          await dispatch({ op: "palette-open", target: trimmed });
          onClose("execute");
        } finally {
          inFlightRef.current = false;
        }
        return;
      }

      if (candidate.actionKind === "prefill") {
        setQuery(candidate.payload);
        if (inputRef.current) {
          inputRef.current.value = candidate.payload;
          inputRef.current.focus();
          inputRef.current.setSelectionRange(candidate.payload.length, candidate.payload.length);
        }
        await refreshCandidates(candidate.payload, "search");
        return;
      }

      inFlightRef.current = true;
      try {
        let shouldClose = true;
        switch (candidate.actionKind) {
          case "open":
          case "open-input":
            await dispatch({ op: "palette-open", target: candidate.payload });
            break;
          case "apply-preset":
            await dispatch({ op: "apply-sheet-preset", name: candidate.payload });
            break;
          case "focus-koma":
            await dispatch({ op: "focus-koma", komaId: KomaId(candidate.payload) });
            break;
          case "run":
            shouldClose = await executeRunCommand(candidate.payload);
            break;
          case "switch-profile":
            onToast(`Unsupported palette action: ${candidate.actionKind}`);
            break;
        }
        if (shouldClose) onClose("execute");
      } finally {
        inFlightRef.current = false;
      }
    },
    [
      bridge,
      dispatch,
      executeRunCommand,
      getPromptContext,
      items,
      onClose,
      onToast,
      promptMode,
      query,
      refreshCandidates,
      selected,
    ],
  );

  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const executeSelectedRef = useRef(executeSelected);
  executeSelectedRef.current = executeSelected;

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!openRef.current || hasActiveDialog()) return;
      if (composingRef.current || e.isComposing || e.keyCode === 229) {
        e.stopPropagation();
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCloseRef.current("escape");
        return;
      }
      if (e.key === "ArrowDown") {
        e.preventDefault();
        e.stopPropagation();
        const len = itemsRef.current.length;
        if (len > 0) {
          const next = (selectedRef.current + 1) % len;
          selectedRef.current = next;
          setSelected(next);
        }
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        e.stopPropagation();
        const len = itemsRef.current.length;
        if (len > 0) {
          const next = (selectedRef.current - 1 + len) % len;
          selectedRef.current = next;
          setSelected(next);
        }
        return;
      }
      if (e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) void executeSelectedRef.current();
        return;
      }
      e.stopPropagation();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, []);

  const showList = promptMode === "search" || promptMode === "switch-profile";

  return (
    <div
      id="palette-overlay"
      class={open ? "modal-backdrop is-open" : "modal-backdrop"}
      aria-label="Palette"
      aria-hidden={open ? "false" : "true"}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose("escape");
      }}
    >
      <div class="palette-card">
        <div class="palette-header">
          <span class="palette-title">{promptTitles[promptMode]}</span>
          <input
            ref={inputRef}
            type="text"
            class="palette-input"
            value={query}
            placeholder={promptPlaceholders[promptMode]}
            aria-label="Command Palette"
            onCompositionStart={() => {
              composingRef.current = true;
            }}
            onCompositionEnd={(e) => {
              composingRef.current = false;
              const nextVal = e.currentTarget.value;
              setQuery(nextVal);
              if (openRef.current) void refreshCandidates(nextVal, promptModeRef.current);
            }}
            onBlur={() => {
              composingRef.current = false;
            }}
            onInput={(e) => {
              const nextVal = e.currentTarget.value;
              setQuery(nextVal);
              if (openRef.current) void refreshCandidates(nextVal, promptModeRef.current);
            }}
          />
        </div>
        <ul class="palette-list" role="listbox" hidden={!showList}>
          {items.length === 0 ? (
            <li class="palette-empty">No matching candidates</li>
          ) : (
            items.map((item, idx) => (
              <li
                key={`${item.actionKind}:${item.payload}:${String(idx)}`}
                ref={idx === selected ? selectedItemRef : null}
                class={idx === selected ? "palette-item is-selected" : "palette-item"}
                role="option"
                aria-selected={idx === selected ? "true" : "false"}
                onMouseDown={(e) => {
                  e.preventDefault();
                  setSelected(idx);
                  void executeSelected(idx);
                }}
              >
                {item.label}
              </li>
            ))
          )}
        </ul>
      </div>
    </div>
  );
}
