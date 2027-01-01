import type { BrowserWindow } from "electron";
import { waitUntil } from "../helpers/wait-until.js";
import type { SheetStack } from "../../src/features/sheet/sheet-stack.main.js";
import type { TerminalManager } from "../../src/features/terminal/terminal-manager.main.js";
import type { WebKomaRegistry } from "../../src/features/web/web-koma-registry.main.js";
import type { WorkspaceReconciler } from "../../src/features/workspace/reconciler.main.js";
import type { DesktopCommandRequest, DesktopCommandResult } from "../../src/platform/contract.js";

export interface SmokeContext {
  tempDir: string;
  win: BrowserWindow;
  stack: SheetStack;
  webRegistry: WebKomaRegistry;
  terminals: TerminalManager;
  reconciler: WorkspaceReconciler;
  executeCommand: (req: DesktopCommandRequest) => DesktopCommandResult;
}

export const waitFor = (condition: () => boolean, what: string) =>
  waitUntil(condition, 3000, `smoke check: ${what}`, 10);
