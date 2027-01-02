import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { packager } from "@electron/packager";

/** @typedef {"darwin" | "win32" | "linux"} TargetPlatform */
/** @typedef {"arm64" | "x64"} TargetArch */

/** @param {string[]} argv */
function parseArgs(argv) {
  /** @type {Map<string, string>} */
  const args = new Map();
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    if (!key?.startsWith("--")) {
      throw new Error(`Unexpected argument: ${key}`);
    }
    const val = argv[i + 1];
    if (val === undefined || val.startsWith("--")) {
      throw new Error(`Missing value for ${key}`);
    }
    args.set(key.slice(2), val);
    i += 1;
  }
  return args;
}

/**
 * @param {Map<string, string>} args
 * @param {string} name
 */
function required(args, name) {
  const val = args.get(name);
  if (!val) {
    throw new Error(`Missing required option: --${name}`);
  }
  return val;
}

/**
 * @param {string} value
 * @returns {TargetPlatform}
 */
function parsePlatform(value) {
  if (value === "darwin" || value === "win32" || value === "linux") {
    return value;
  }
  throw new Error(`Unsupported platform: ${value}`);
}

/**
 * @param {string} value
 * @returns {TargetArch}
 */
function parseArch(value) {
  if (value === "arm64" || value === "x64") {
    return value;
  }
  throw new Error(`Unsupported arch: ${value}`);
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const desktopRoot = dirname(dirname(fileURLToPath(import.meta.url)));
  const platform = parsePlatform(required(args, "platform"));
  const arch = parseArch(required(args, "arch"));
  const name = required(args, "name");
  const appVersion = required(args, "app-version");
  const cli = resolve(required(args, "cli"));
  const out = resolve(required(args, "out"));
  const iconArg = args.get("icon");
  const icon = iconArg ? resolve(iconArg) : undefined;
  const bundleId = args.get("bundle-id");
  const signIdentity = args.get("sign-identity");

  if (!existsSync(cli)) {
    throw new Error(`Missing CLI binary: ${cli}`);
  }
  if (icon && !existsSync(icon)) {
    throw new Error(`Missing icon file: ${icon}`);
  }

  /** @type {Parameters<typeof packager>[0]} */
  const options = {
    dir: desktopRoot,
    name,
    platform,
    arch,
    appVersion,
    out,
    overwrite: true,
    prune: false,
    ignore: [
      /\.test\.js$/,
      /^\/(?!package\.json$|dist(?:\/|$))/,
      /^\/dist\/(?!src(?:\/|$)|renderer(?:\/|$)|assets(?:\/|$)|koma\.node$)/,
    ],
    // Keep the CLI under resourcesPath (Contents/Resources/koma on macOS,
    // resources/koma(.exe) on Windows/Linux) to avoid case-insensitive name
    // collisions with the main GUI executable (Koma / Koma.exe).
    extraResource: [cli],
  };

  if (icon) {
    options.icon = icon;
  }

  if (platform === "darwin") {
    if (!bundleId) {
      throw new Error("Missing required option for darwin: --bundle-id");
    }
    if (!icon) {
      throw new Error("Missing required option for darwin: --icon");
    }
    options.appBundleId = bundleId;
    options.protocols = [
      { name: "HTTP", schemes: ["http"] },
      { name: "HTTPS", schemes: ["https"] },
    ];
    options.extendInfo = {
      NSLocalNetworkUsageDescription:
        "Koma needs access to devices and services on your local network.",
    };
    if (signIdentity && signIdentity !== "-") {
      options.osxSign = {
        identity: signIdentity,
        continueOnError: false,
      };
    }
  } else if (platform === "win32") {
    options.win32metadata = {
      CompanyName: "nekonata, Inc.",
      FileDescription: "Koma",
      OriginalFilename: `${name}.exe`,
      ProductName: name,
    };
  }

  const appPaths = await packager(options);
  process.stdout.write(`${appPaths.join("\n")}\n`);
}

main().catch((err) => {
  process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
  process.exit(1);
});
