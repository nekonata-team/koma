import { isAbsolute } from "node:path";
import { isValidKomaId } from "../../shared/ids.js";
import type { TerminalCellMetrics } from "../../platform/ipc.js";
import { computeTerminalGrid, type TerminalGridSize } from "../sheet/layout.shared.js";
import type {
  KeyActionKind,
  KeyModifiers,
  KomaId,
  NativeTerminalBridge,
  OverlayState,
  SurfaceBounds,
  TerminalEnvVar,
  TerminalMouseInput,
  TerminalPollResult,
  TerminalSurfaceAction,
  TerminalProgramStatus,
} from "../../platform/contract.js";

export interface ClipboardAdapter {
  readText(): Promise<string>;
  writeText(text: string): void;
}

export interface TerminalSpawnRequest {
  komaId: KomaId;
  cols: number;
  rows: number;
  cellPxW: number;
  cellPxH: number;
  bounds: SurfaceBounds;
  cwd?: string | undefined;
  shell?: string | undefined;
  dark?: boolean | undefined;
  command?: string | undefined;
  restored?: boolean | undefined;
  sessionPrefixes?: string[] | undefined;
  profileId?: string | undefined;
  socketPath?: string | undefined;
  extraEnv?: TerminalEnvVar[] | undefined;
}

export interface ManagedTerminalSnapshot {
  komaId: KomaId;
  cwd: string | undefined;
  title: string | undefined;
  exited: boolean;
  zoomFactor: number;
  focused: boolean;
  visible: boolean;
}

export interface TerminalContextMenuEvent {
  komaId: KomaId;
  clientX: number;
  clientY: number;
  selectedText: string | null;
  linkUrl: string | null;
}

export interface TerminalEventSink {
  onTitleChanged?(komaId: KomaId, title: string): void;
  onPwdChanged?(komaId: KomaId, cwd: string): void;
  onExited?(komaId: KomaId): void;
  onBell?(komaId: KomaId): void;
  onPromptStarted?(komaId: KomaId): void;
  onPromptSubmitted?(komaId: KomaId): void;
  onNotification?(komaId: KomaId, title: string, body: string): void;
  onProgramStatus?(komaId: KomaId, status: TerminalProgramStatus): void;
  onContextMenu?(event: TerminalContextMenuEvent): void;
}

interface ManagedTerminalEntry {
  selecting?: boolean;
  lastCellWidthPx?: number;
  lastCellHeightPx?: number;
  lastGrid?: TerminalGridSize;
  shell?: string | undefined;
  komaId: KomaId;
  cwd: string | undefined;
  title: string | undefined;
  exited: boolean;
  zoomFactor: number;
  focused: boolean;
  visible: boolean;
}

function quoteDropPath(path: string, shell: string | undefined): string | null {
  if (!isAbsolute(path)) return null;
  if (process.platform === "win32") {
    const name = (shell ?? "cmd.exe")
      .split(/[\\/]/)
      .at(-1)
      ?.toLowerCase()
      .replace(/\.exe$/, "");
    if (name === "cmd") return /[%!"]/.test(path) ? null : `"${path}" `;
    if (name === "pwsh" || name === "powershell") return `'${path.replaceAll("'", "''")}' `;
  }
  return `'${path.replaceAll("'", "'\\''")}' `;
}

const ALLOWED_LINK_PROTOCOLS = new Set(["http:", "https:", "file:", "mailto:"]);

export function isSafeExternalLink(rawUrl: string): boolean {
  try {
    const parsed = new URL(rawUrl);
    return ALLOWED_LINK_PROTOCOLS.has(parsed.protocol);
  } catch {
    return false;
  }
}

export class TerminalManager {
  copyOnSelect = false;
  defaultShell: string | undefined;
  defaultDark: boolean | undefined;
  private readonly entries = new Map<KomaId, ManagedTerminalEntry>();
  private readonly native: NativeTerminalBridge;
  private readonly clipboard: ClipboardAdapter;
  private readonly openExternal: (url: string) => void;
  private readonly events: TerminalEventSink;
  private defaultZoom: number;

  constructor(options: {
    native: NativeTerminalBridge;
    clipboard: ClipboardAdapter;
    openExternal: (url: string) => void;
    events?: TerminalEventSink | undefined;
    defaultZoom?: number | undefined;
  }) {
    this.native = options.native;
    this.clipboard = options.clipboard;
    this.openExternal = options.openExternal;
    this.events = options.events ?? {};
    this.defaultZoom = options.defaultZoom ?? 1.0;
  }

  setDefaultZoom(zoom: number): void {
    this.defaultZoom = zoom;
  }

  reloadSettings(dark: boolean): void {
    this.defaultDark = dark;
    this.native.terminalReloadSettings(dark);
  }

  spawnTerminal(req: TerminalSpawnRequest): ManagedTerminalSnapshot {
    if (!isValidKomaId(req.komaId)) {
      throw new Error("invalid KomaId format");
    }
    if (this.entries.has(req.komaId)) {
      throw new Error(`Terminal session already exists for KomaId: ${req.komaId}`);
    }

    const resolvedCommand = req.restored
      ? (this.native.terminalResolveRestoreCommand(req.command, req.sessionPrefixes ?? []) ??
        undefined)
      : req.command;

    const env: TerminalEnvVar[] = [
      { key: "KOMA_KOMA_ID", value: req.komaId },
      ...(req.profileId ? [{ key: "KOMA_PROFILE_ID", value: req.profileId }] : []),
      ...(req.socketPath ? [{ key: "KOMA_SOCKET", value: req.socketPath }] : []),
      ...(req.extraEnv ?? []),
    ];

    const shell = req.shell ?? this.defaultShell;
    const dark = req.dark ?? this.defaultDark;
    this.native.terminalSpawn({
      komaId: req.komaId,
      cols: req.cols,
      rows: req.rows,
      cellPxW: req.cellPxW,
      cellPxH: req.cellPxH,
      bounds: req.bounds,
      cwd: req.cwd,
      shell,
      dark,
      command: resolvedCommand,
      extraEnv: env,
    });

    const entry: ManagedTerminalEntry = {
      shell,
      komaId: req.komaId,
      cwd: req.cwd,
      title: undefined,
      exited: false,
      zoomFactor: 1.0,
      focused: false,
      visible: true,
      lastGrid: {
        cols: req.cols,
        rows: req.rows,
        cellPxW: req.cellPxW,
        cellPxH: req.cellPxH,
      },
    };
    this.entries.set(req.komaId, entry);
    return { ...entry };
  }

  updateOverlay(komaId: KomaId, bounds: SurfaceBounds, overlay: OverlayState): void {
    const entry = this.requireEntry(komaId);
    this.native.terminalUpdateOverlay(komaId, bounds, overlay);
    entry.focused = overlay.focused;
    entry.visible = overlay.visible;
    if (!entry.visible) entry.selecting = false;
  }

  resize(komaId: KomaId, cols: number, rows: number, cellPxW: number, cellPxH: number): void {
    const entry = this.requireEntry(komaId);
    const prev = entry.lastGrid;
    if (
      prev &&
      prev.cols === cols &&
      prev.rows === rows &&
      prev.cellPxW === cellPxW &&
      prev.cellPxH === cellPxH
    ) {
      return;
    }
    this.native.terminalResize(komaId, cols, rows, cellPxW, cellPxH);
    entry.lastGrid = { cols, rows, cellPxW, cellPxH };
  }

  syncLayoutBounds(komaId: KomaId, bounds: SurfaceBounds, metrics: TerminalCellMetrics): void {
    const entry = this.entries.get(komaId);
    if (!entry || entry.zoomFactor !== 1.0) return;
    const grid = computeTerminalGrid(bounds.width, bounds.height, metrics);
    this.resize(komaId, grid.cols, grid.rows, grid.cellPxW, grid.cellPxH);
  }

  sendKey(komaId: KomaId, code: string, mods: KeyModifiers, action: KeyActionKind): boolean {
    this.requireEntry(komaId);
    return this.native.terminalSendKey(komaId, code, mods, action);
  }

  writeInput(komaId: KomaId, text: string): boolean {
    this.requireEntry(komaId);
    return this.native.terminalWriteInput(komaId, text);
  }

  beginSelection(komaId: KomaId, col: number, row: number, taps: number): boolean {
    this.requireEntry(komaId);
    return this.native.terminalBeginSelection(komaId, col, row, taps);
  }

  extendSelection(komaId: KomaId, col: number, row: number): boolean {
    this.requireEntry(komaId);
    return this.native.terminalExtendSelection(komaId, col, row);
  }

  clearSelection(komaId: KomaId): boolean {
    this.requireEntry(komaId);
    return this.native.terminalClearSelection(komaId);
  }

  clearScreen(komaId: KomaId): boolean {
    this.requireEntry(komaId);
    return this.native.terminalClearScreen(komaId);
  }

  pasteText(komaId: KomaId, text: string): boolean {
    this.requireEntry(komaId);
    return text.length > 0 ? this.native.terminalPaste(komaId, text) : false;
  }

  copySelection(komaId: KomaId): string | null {
    this.requireEntry(komaId);
    const text = this.native.terminalCopySelection(komaId);
    if (text && text.length > 0) {
      this.clipboard.writeText(text);
    }
    return text;
  }

  private async pasteFromClipboard(entry: ManagedTerminalEntry): Promise<void> {
    const text = await this.clipboard.readText();
    if (text && this.entries.get(entry.komaId) === entry && entry.visible && entry.focused) {
      this.native.terminalPaste(entry.komaId, text);
    }
  }

  scroll(komaId: KomaId, delta: number, x?: number, y?: number): void {
    this.requireEntry(komaId);
    this.native.terminalScroll(komaId, delta, x, y);
  }

  scrollToBottom(komaId: KomaId): void {
    this.requireEntry(komaId);
    this.native.terminalScrollToBottom(komaId);
  }

  private safeLinkAt(komaId: KomaId, col: number, row: number): string | null {
    this.requireEntry(komaId);
    const url = this.native.terminalLinkAt(komaId, col, row);
    return url && isSafeExternalLink(url) ? url : null;
  }

  openLinkAt(komaId: KomaId, col: number, row: number): string | null {
    const url = this.safeLinkAt(komaId, col, row);
    if (url) this.openExternal(url);
    return url;
  }

  adjustZoom(komaId: KomaId, step: number): number {
    const entry = this.requireEntry(komaId);
    const next = this.native.terminalAdjustZoom(komaId, step, this.defaultZoom);
    entry.zoomFactor = next;
    return next;
  }

  pinchZoom(komaId: KomaId, scale: number): number {
    const entry = this.requireEntry(komaId);
    const next = this.native.terminalPinchZoom(komaId, scale);
    entry.zoomFactor = next;
    return next;
  }

  sendMouse(komaId: KomaId, input: TerminalMouseInput): boolean {
    this.requireEntry(komaId);
    return this.native.terminalSendMouse(komaId, input);
  }

  surfaceAction(komaId: KomaId, action: TerminalSurfaceAction): "pointer" | void | Promise<void> {
    const entry = this.entries.get(komaId);
    if (!entry) return;
    if (action.kind === "resize") {
      this.resize(komaId, action.cols, action.rows, action.cellPxW, action.cellPxH);
      return;
    }
    if (!entry.visible) return;
    if (action.kind === "drop-file") {
      const text = quoteDropPath(action.path, entry.shell);
      if (text) this.native.terminalPaste(komaId, text);
      return;
    }
    // A click can arrive before Workspace focus is propagated; pointer input stays scoped to the visible Koma.
    if (
      action.kind !== "mouse" &&
      action.kind !== "scroll" &&
      action.kind !== "pinch-zoom" &&
      !entry.focused
    ) {
      return;
    }
    switch (action.kind) {
      case "text":
        this.writeInput(komaId, action.text);
        return;
      case "key":
        if (
          action.action === "press" &&
          (action.code === "Enter" || action.code === "NumpadEnter") &&
          !action.mods.shift &&
          !action.mods.control &&
          !action.mods.alt &&
          !action.mods.logo
        ) {
          this.events.onPromptSubmitted?.(komaId);
        }
        this.sendKey(komaId, action.code, action.mods, action.action);
        return;
      case "scroll":
        this.scroll(komaId, action.lines, action.x, action.y);
        if (
          entry.selecting &&
          action.x !== undefined &&
          action.y !== undefined &&
          entry.lastCellWidthPx &&
          entry.lastCellHeightPx
        ) {
          const col = Math.max(0, Math.floor(action.x / entry.lastCellWidthPx));
          const row = Math.max(0, Math.floor(action.y / entry.lastCellHeightPx));
          this.extendSelection(komaId, col, row);
        }
        return;
      case "pinch-zoom":
        this.pinchZoom(komaId, action.scale);
        return;
      case "select-all":
        entry.selecting = false;
        this.native.terminalSelectAll(komaId);
        return;
      case "copy":
        this.copySelection(komaId);
        return;
      case "paste":
        return this.pasteFromClipboard(entry);
      case "mouse": {
        const { input, taps } = action;
        entry.lastCellWidthPx = input.cellWidthPx;
        entry.lastCellHeightPx = input.cellHeightPx;
        const left = input.button === "left";
        const selecting = entry.selecting;
        if (left && input.action !== "motion") entry.selecting = false;
        if (!input.mods.shift && this.sendMouse(komaId, input)) return;
        const col = Math.floor(input.x / input.cellWidthPx);
        const row = Math.floor(input.y / input.cellHeightPx);
        const linkModifier = process.platform === "darwin" ? input.mods.logo : input.mods.control;
        if (input.action === "press" && left) {
          if (linkModifier && this.openLinkAt(komaId, col, row)) return;
          entry.selecting = this.beginSelection(komaId, col, row, taps);
        } else if (input.action === "press" && input.button === "right") {
          const selectedText = this.native.terminalCopySelection(komaId) ?? null;
          const linkUrl = this.safeLinkAt(komaId, col, row);
          this.events.onContextMenu?.({
            komaId,
            clientX: action.clientX ?? input.x,
            clientY: action.clientY ?? input.y,
            selectedText,
            linkUrl,
          });
        } else if (input.action === "motion") {
          if (input.anyButtonPressed) {
            if (selecting) this.extendSelection(komaId, col, row);
          } else if (linkModifier && this.safeLinkAt(komaId, col, row)) return "pointer";
        } else if (input.action === "release" && left && selecting && this.copyOnSelect) {
          this.copySelection(komaId);
        }
        return;
      }
    }
    return undefined;
  }

  pollAll(includeFrame = false): Map<KomaId, TerminalPollResult> {
    const results = new Map<KomaId, TerminalPollResult>();
    for (const [komaId, entry] of this.entries) {
      const outcome = this.native.terminalPoll(komaId, includeFrame);
      results.set(komaId, outcome);
      if (outcome.titleChanged !== undefined) {
        entry.title = outcome.titleChanged;
        this.events.onTitleChanged?.(komaId, outcome.titleChanged);
      }
      if (outcome.pwdChanged !== undefined && isAbsolute(outcome.pwdChanged)) {
        entry.cwd = outcome.pwdChanged;
        this.events.onPwdChanged?.(komaId, outcome.pwdChanged);
      }
      if (outcome.clipboardWrite !== undefined) {
        this.clipboard.writeText(outcome.clipboardWrite);
      }
      if (outcome.openLink !== undefined && isSafeExternalLink(outcome.openLink)) {
        this.openExternal(outcome.openLink);
      }
      for (const note of outcome.notifications) {
        this.events.onNotification?.(komaId, note.title, note.body);
      }
      for (const status of outcome.programStatuses ?? []) {
        this.events.onProgramStatus?.(komaId, status);
      }
      if (outcome.bell) {
        this.events.onBell?.(komaId);
      }
      if (outcome.promptStarted) {
        this.events.onPromptStarted?.(komaId);
      }
      if (outcome.exited && !entry.exited) {
        entry.exited = true;
        this.events.onExited?.(komaId);
      }
    }
    return results;
  }

  closeTerminal(komaId: KomaId): boolean {
    if (!this.entries.delete(komaId)) {
      return false;
    }
    return this.native.terminalClose(komaId);
  }

  disposeAll(): number {
    let closed = 0;
    for (const komaId of this.entries.keys()) {
      if (this.closeTerminal(komaId)) {
        closed += 1;
      }
    }
    return closed;
  }

  getSnapshot(komaId: KomaId): ManagedTerminalSnapshot | undefined {
    const entry = this.entries.get(komaId);
    return entry ? { ...entry } : undefined;
  }

  listKomaIds(): KomaId[] {
    return [...this.entries.keys()];
  }

  private requireEntry(komaId: KomaId): ManagedTerminalEntry {
    const entry = this.entries.get(komaId);
    if (!entry) {
      throw new Error(`Unknown terminal KomaId: ${komaId}`);
    }
    return entry;
  }
}
