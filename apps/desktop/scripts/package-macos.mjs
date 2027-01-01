import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { packager } from "@electron/packager";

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

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const desktopRoot = dirname(dirname(fileURLToPath(import.meta.url)));
  const name = required(args, "name");
  const bundleId = required(args, "bundle-id");
  const appVersion = required(args, "app-version");
  const icon = resolve(required(args, "icon"));
  const cli = resolve(required(args, "cli"));
  const out = resolve(required(args, "out"));
  const signIdentity = args.get("sign-identity");

  if (!existsSync(icon)) {
    throw new Error(`Missing icon file: ${icon}`);
  }
  if (!existsSync(cli)) {
    throw new Error(`Missing CLI binary: ${cli}`);
  }

  /** @type {Parameters<typeof packager>[0]} */
  const options = {
    dir: desktopRoot,
    name,
    platform: "darwin",
    arch: "arm64",
    appBundleId: bundleId,
    appVersion,
    icon,
    out,
    overwrite: true,
    prune: false,
    protocols: [
      { name: "HTTP", schemes: ["http"] },
      { name: "HTTPS", schemes: ["https"] },
    ],
    extendInfo: {
      NSLocalNetworkUsageDescription:
        "Koma needs access to devices and services on your local network.",
    },
    ignore: [
      /\.test\.js$/,
      /^\/(?!package\.json$|dist(?:\/|$))/,
      /^\/dist\/(?!src(?:\/|$)|renderer(?:\/|$)|assets(?:\/|$)|koma\.node$)/,
    ],
    // APFS is case-insensitive, so Contents/MacOS/koma collides with the main
    // GUI executable Contents/MacOS/Koma. Keep the CLI under Contents/Resources/
    // where Electron's process.resourcesPath resolves it and @electron/osx-sign
    // signs it before finalizing the bundle.
    extraResource: [cli],
  };

  if (signIdentity && signIdentity !== "-") {
    options.osxSign = {
      identity: signIdentity,
      continueOnError: false,
    };
  }

  const appPaths = await packager(options);
  process.stdout.write(`${appPaths.join("\n")}\n`);
}

main().catch((err) => {
  process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
  process.exit(1);
});
