import { Menu, type BrowserWindow } from "electron";
import type { SheetStack } from "../sheet/sheet-stack.main.js";
import {
  buildApplicationMenuTemplate,
  matchWorkspaceShortcut,
  type WorkspaceShortcutMatch,
} from "./shortcuts.main.js";
import type { DesktopConfigSnapshot } from "../../platform/contract.js";

export function attachWorkspaceInput(
  win: BrowserWindow,
  stack: SheetStack,
  workspaceIsActive: () => boolean,
  initialConfig: DesktopConfigSnapshot,
  isHeadless: boolean,
  runShortcut: (action: WorkspaceShortcutMatch) => void,
) {
  const ui = stack.overlay.webContents;
  let workspaceShortcuts = initialConfig.workspaceShortcuts;
  const routeWorkspaceInput = (event: Electron.Event, input: Electron.Input) => {
    if (!workspaceIsActive() || !win.isFocused()) return;
    const action = matchWorkspaceShortcut(workspaceShortcuts, input);
    if (!action) return;
    event.preventDefault();
    if (
      input.type === "keyDown" &&
      (!input.isAutoRepeat ||
        (typeof action === "string" &&
          (action.startsWith("switch-sheet-") ||
            action === "focus-prev-koma" ||
            action === "focus-next-koma")))
    ) {
      runShortcut(action);
    }
  };
  ui.on("before-input-event", routeWorkspaceInput);
  for (const layer of stack.layers) {
    layer.strip.webContents.on("before-input-event", routeWorkspaceInput);
  }

  const updateWorkspaceMenu = (config: DesktopConfigSnapshot): void => {
    workspaceShortcuts = config.workspaceShortcuts;
    if (isHeadless) return;
    Menu.setApplicationMenu(
      Menu.buildFromTemplate(
        buildApplicationMenuTemplate(workspaceShortcuts, config.actionLabels, runShortcut),
      ),
    );
  };

  return { routeWorkspaceInput, updateWorkspaceMenu, getShortcuts: () => workspaceShortcuts };
}
