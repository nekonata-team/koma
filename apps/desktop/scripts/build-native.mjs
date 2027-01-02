import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, renameSync, rmSync } from "node:fs";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const desktopRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const repoRoot = resolve(desktopRoot, "..", "..");
const targetDir = process.env.CARGO_TARGET_DIR
  ? resolve(repoRoot, process.env.CARGO_TARGET_DIR)
  : join(repoRoot, "target");

const profile = process.env.KOMA_NATIVE_PROFILE === "release" ? "release" : "debug";
const cargoArgs = ["build", "--locked", "-p", "koma-desktop"];
if (profile === "release") {
  cargoArgs.push("--release");
}

// Prevent libghostty-vt's build.zig (unpacked under target/) from walking up
// into Koma's .git and panicking on Koma release tags (e.g. v0.15.0 != v1.1.0).
const ceilingDirs = process.env.GIT_CEILING_DIRECTORIES
  ? `${repoRoot}${delimiter}${process.env.GIT_CEILING_DIRECTORIES}`
  : repoRoot;

execFileSync("cargo", cargoArgs, {
  cwd: repoRoot,
  stdio: "inherit",
  env: { ...process.env, GIT_CEILING_DIRECTORIES: ceilingDirs },
});

const libName =
  process.platform === "darwin"
    ? "libkoma_desktop.dylib"
    : process.platform === "win32"
      ? "koma_desktop.dll"
      : "libkoma_desktop.so";

const builtPath = join(targetDir, profile, libName);
if (!existsSync(builtPath)) {
  throw new Error(`Expected built N-API library at ${builtPath}`);
}

const outDir = join(desktopRoot, "dist");
mkdirSync(outDir, { recursive: true });
// A running Electron may still have the old signed addon memory-mapped on macOS.
const stagedPath = join(outDir, `.koma.node.${process.pid}`);
try {
  copyFileSync(builtPath, stagedPath);
  renameSync(stagedPath, join(outDir, "koma.node"));
} finally {
  rmSync(stagedPath, { force: true });
}
