import {
  bindNativeDesktopBridge,
  bindNativeTerminalBridge,
  type NativeDesktopBridge,
  type NativeTerminalBridge,
} from "./generated/native.js";
import { PROTOCOL_VERSION } from "./ipc.js";
import { nativeAddonPath } from "./paths.js";

let cachedBridge: NativeDesktopBridge | undefined;

export function loadNativeBridge(): NativeDesktopBridge {
  const raw: unknown = require(nativeAddonPath());
  return assertNativeContract(raw);
}

export function getNativeBridge(): NativeDesktopBridge {
  cachedBridge ??= loadNativeBridge();
  return cachedBridge;
}

export function loadTerminalBridge(): NativeTerminalBridge {
  const raw: unknown = require(nativeAddonPath());
  return assertTerminalContract(raw);
}

export function assertNativeContract(candidate: unknown): NativeDesktopBridge {
  const bridge = bindNativeDesktopBridge(candidate);
  const info = bridge.desktopInfo();
  if (info.protocolVersion !== PROTOCOL_VERSION) {
    throw new Error(
      `Native protocol mismatch: expected ${PROTOCOL_VERSION}, got ${String(info.protocolVersion)}`,
    );
  }
  return bridge;
}

export function assertTerminalContract(candidate: unknown): NativeTerminalBridge {
  return bindNativeTerminalBridge(candidate);
}
