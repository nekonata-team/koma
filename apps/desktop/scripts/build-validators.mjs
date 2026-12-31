import { execFileSync } from "node:child_process";
import { renameSync } from "node:fs";

// ttsc uses its own Go toolchain. A host GOROOT can point at a different compiler.
const env = { ...process.env };
delete env.GOROOT;
execFileSync("vp", ["exec", "ttsc", "-p", "tsconfig.validators.json"], { env, stdio: "inherit" });

const entries = [
  {
    entry: "dist/typia/platform/generated/native.js",
    dest: "dist/src/platform/generated",
    name: "native",
  },
  {
    entry: "dist/typia/platform/ipc-validators.js",
    dest: "dist/src/platform",
    name: "ipc-validators",
  },
];

for (const { entry, dest, name } of entries) {
  execFileSync(
    "vp",
    [
      "pack",
      entry,
      "--format",
      "cjs",
      "--platform",
      "node",
      "--deps.alwaysBundle",
      "typia",
      "-d",
      dest,
      "--no-clean",
    ],
    { stdio: "inherit" },
  );
  renameSync(`${dest}/${name}.cjs`, `${dest}/${name}.js`);
}
