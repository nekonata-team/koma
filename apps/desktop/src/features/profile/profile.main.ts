import type {
  DesktopStartOptions,
  DesktopStartResult,
  NativeDesktopBridge,
} from "../../platform/contract.js";

export interface ParsedStartupArgs {
  profile?: string | undefined;
  private: boolean;
  smoke: boolean;
}

export type ProfileSessionOutcome =
  | { kind: "delegated"; profileId: string; socketPath: string }
  | { kind: "started"; session: DesktopStartResult };

export interface ElectronAppPathTarget {
  setPath(name: "userData", path: string): void;
}

function isTruthyEnv(raw: string | undefined): boolean {
  if (!raw) return false;
  const normalized = raw.trim().toLowerCase();
  return (
    normalized !== "0" && normalized !== "false" && normalized !== "no" && normalized !== "off"
  );
}

export function parseStartupArgs(
  argv: string[],
  env: Record<string, string | undefined> = process.env,
): ParsedStartupArgs {
  let profile: string | undefined;
  let isPrivate = isTruthyEnv(env.KOMA_PRIVATE);
  let smoke = false;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--smoke") {
      smoke = true;
    } else if (arg === "--private") {
      isPrivate = true;
    } else if (arg === "--profile") {
      const value = argv[i + 1];
      if (!value) {
        throw new Error("--profile requires a name");
      }
      if (profile !== undefined) {
        throw new Error("Specify --profile only once");
      }
      profile = value;
      i += 1;
    } else if (arg?.startsWith("--profile=")) {
      const value = arg.slice("--profile=".length);
      if (!value) {
        throw new Error("--profile requires a name");
      }
      if (profile !== undefined) {
        throw new Error("Specify --profile only once");
      }
      profile = value;
    }
  }

  if (isPrivate && profile !== undefined) {
    throw new Error("--private and --profile cannot be combined");
  }

  return { profile, private: isPrivate, smoke };
}

export function startProfileSession(
  native: NativeDesktopBridge,
  parsed: ParsedStartupArgs,
  env: Record<string, string | undefined> = process.env,
  appPath?: string,
  hostDark?: boolean,
): ProfileSessionOutcome {
  const options: DesktopStartOptions = {
    appPath,
    profile: parsed.profile,
    private: parsed.private,
    stateDir: env.KOMA_STATE_DIR,
    configPath: env.KOMA_CONFIG,
    socketPath: env.KOMA_SOCKET,
    hostDark,
  };

  const result = native.startDesktopSession(options);
  if (result.status === "delegated") {
    return {
      kind: "delegated",
      profileId: result.profileId ?? result.sessionId,
      socketPath: result.socketPath,
    };
  }
  return { kind: "started", session: result };
}

export function applyElectronProfilePaths(
  appTarget: ElectronAppPathTarget,
  session: DesktopStartResult,
): void {
  if (session.userDataDir.length > 0) {
    appTarget.setPath("userData", session.userDataDir);
  }
}
