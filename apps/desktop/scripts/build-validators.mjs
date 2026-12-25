import { execFileSync } from "node:child_process";
import { renameSync } from "node:fs";

// ttsc uses its own Go toolchain. A host GOROOT can point at a different compiler.
const env = { ...process.env };
delete env.GOROOT;
execFileSync("vp", ["exec", "ttsc", "-p", "tsconfig.validators.json"], { env, stdio: "inherit" });

const dest = "dist/src/platform/generated";
execFileSync(
  "vp",
  [
    "pack",
    "dist/typia/platform/generated/native.js",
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
renameSync(dest + "/native.cjs", dest + "/native.js");
