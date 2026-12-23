import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

// Compiled location: dist/src/platform/paths.js
const distSrcDir = dirname(__dirname);
const distDir = dirname(distSrcDir);
const rendererDistDir = join(distDir, "renderer");

export function nativeAddonPath(): string {
  return join(distDir, "koma.node");
}

export function localPreloadPath(): string {
  return join(distSrcDir, "preload", "index.js");
}

export function webDocStartPreloadPath(): string {
  return join(distSrcDir, "preload", "web-doc-start.js");
}

export function overlayUiPath(): string {
  return join(rendererDistDir, "overlay.html");
}

export function overlayUiUrl(): string {
  return pathToFileURL(overlayUiPath()).toString();
}

export function stripUiPath(): string {
  return join(rendererDistDir, "strip.html");
}

export function stripUiUrl(): string {
  return pathToFileURL(stripUiPath()).toString();
}

export function pieMenuUiPath(): string {
  return join(rendererDistDir, "pie-menu.html");
}

export function pieMenuUiUrl(): string {
  return pathToFileURL(pieMenuUiPath()).toString();
}

export function resolveDesktopAssetPath(filename: string): string {
  const desktopRoot = dirname(distDir);
  const repoRoot = dirname(dirname(desktopRoot));
  const candidates = [
    join(distDir, "assets", filename),
    join(repoRoot, "crates", "koma-app", "assets", filename),
  ];
  for (const candidate of candidates) {
    if (existsSync(candidate)) {
      return candidate;
    }
  }
  throw new Error(`Unable to locate desktop asset: ${filename}`);
}

export function bundledCliDir(): string | undefined {
  const exe = process.platform === "win32" ? "koma.exe" : "koma";
  const desktopRoot = dirname(distDir);
  const repoRoot = dirname(dirname(desktopRoot));
  const targetDir = process.env.CARGO_TARGET_DIR || join(repoRoot, "target");
  const candidates = [
    process.resourcesPath,
    join(targetDir, "release"),
    join(targetDir, "debug"),
  ].filter((dir): dir is string => typeof dir === "string" && dir.length > 0);
  return candidates.find((dir) => existsSync(join(dir, exe)));
}
