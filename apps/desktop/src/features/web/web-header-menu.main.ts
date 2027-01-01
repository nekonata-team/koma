import { clipboard, Menu } from "electron";
import type { KomaId } from "../../platform/contract.js";
import { menuAccelerator, type ShortcutBindingLike } from "../workspace/shortcuts.main.js";
import type { WebKomaRegistry } from "./web-koma-registry.main.js";

type WebMenuAction =
  | "edit-focused-url"
  | "history-back-focused-web"
  | "history-forward-focused-web"
  | "reload-focused-web"
  | "reload-ignoring-cache"
  | "toggle-vimium"
  | "open-devtools";

function sitePermissionsMenu(
  registry: WebKomaRegistry,
  source: Electron.WebContents,
  toast: (message: string) => void,
): Electron.Menu | null {
  const site = registry.permissions.sitePermissions(source.getURL());
  if (!site) return null;
  const { origin, items } = site;
  return Menu.buildFromTemplate([
    { label: origin, enabled: false },
    { type: "separator" },
    ...items.map(({ key, label, granted }): Electron.MenuItemConstructorOptions => {
      if (granted === undefined) return { label: label + ": Ask", enabled: false };
      return {
        label: label + (granted ? ": Allowed" : ": Blocked"),
        submenu: [
          {
            label: "Reset to Ask",
            click: () => {
              if (source.isDestroyed() || URL.parse(source.getURL())?.origin !== origin) return;
              try {
                registry.permissions.resetStoredPermission(origin, key);
                toast(label + ": Ask next time");
              } catch {
                toast("Could not save site permissions");
              }
            },
          },
        ],
      };
    }),
  ]);
}

export function buildWebHeaderMenu(
  registry: WebKomaRegistry,
  komaId: KomaId,
  bindings: readonly ShortcutBindingLike[],
  run: (action: WebMenuAction) => void,
  toast: (message: string) => void,
): Electron.Menu | null {
  const source = registry.getRawView(komaId)?.webContents;
  if (!source || source.isDestroyed()) return null;
  const state = registry.webManager.getState(komaId);
  const url = state?.lastError?.validatedURL || source.getURL() || state?.url || "";
  const parsed = URL.parse(url);
  const permissions = sitePermissionsMenu(registry, source, toast);
  const command = (label: string, action: WebMenuAction): Electron.MenuItemConstructorOptions => {
    const binding = bindings.find((item) => item.action === action);
    const accelerator = binding && menuAccelerator(binding.chord);
    return {
      label,
      ...(accelerator && { accelerator, registerAccelerator: false }),
      click: () => run(action),
    };
  };
  return Menu.buildFromTemplate([
    {
      label: parsed?.host || (parsed?.protocol === "file:" ? "Local File" : "Web Koma"),
      enabled: false,
    },
    { type: "separator" },
    command("Edit URL", "edit-focused-url"),
    {
      label: "Copy URL",
      enabled: !!url,
      click: () => {
        void clipboard.writeText(url).then(
          () => toast("URL copied"),
          () => toast("Could not copy URL"),
        );
      },
    },
    { type: "separator" },
    {
      ...command("Back", "history-back-focused-web"),
      enabled: source.navigationHistory.canGoBack(),
    },
    {
      ...command("Forward", "history-forward-focused-web"),
      enabled: source.navigationHistory.canGoForward(),
    },
    command("Reload", "reload-focused-web"),
    command("Reload Ignoring Cache", "reload-ignoring-cache"),
    { type: "separator" },
    {
      label: "Site Permissions",
      enabled: !!permissions,
      ...(permissions && { submenu: permissions }),
    },
    {
      ...command("Vimium", "toggle-vimium"),
      type: "checkbox",
      checked: registry.bridges.isVimiumEnabled(komaId, url),
    },
    command("Developer Tools", "open-devtools"),
  ]);
}
