import { execFileSync } from "node:child_process";
import { renameSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const desktopRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const outDir = join(desktopRoot, "dist", "src", "preload");

for (const name of ["index", "web-doc-start"]) {
  execFileSync(
    "vp",
    [
      "pack",
      `src/preload/${name}.ts`,
      "--format",
      "cjs",
      "--platform",
      "node",
      "--deps.neverBundle",
      "electron",
      "-d",
      outDir,
      "--no-clean",
    ],
    { cwd: desktopRoot, stdio: "inherit" },
  );
  renameSync(join(outDir, `${name}.cjs`), join(outDir, `${name}.js`));
}
