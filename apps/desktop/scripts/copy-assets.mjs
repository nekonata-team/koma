import { cpSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const repoRoot = dirname(dirname(root));
const distAssets = join(root, "dist", "assets");
const rustAssets = join(repoRoot, "crates", "koma-app", "assets");
const rustResources = join(repoRoot, "crates", "koma-app", "resources");

mkdirSync(distAssets, { recursive: true });
for (const file of ["WebNavigation.js", "WebNotifications.js", "KomaAPI.js"]) {
  cpSync(join(rustAssets, file), join(distAssets, file));
}
cpSync(join(rustResources, "icon_1024.png"), join(distAssets, "icon_1024.png"));
