import {
  assertNativeContract,
  assertTerminalContract,
  type NativeDesktopBridge,
  type NativeTerminalBridge,
} from "../shared/contract.js";
import { nativeAddonPath } from "./paths.js";

export function loadNativeBridge(): NativeDesktopBridge {
  const raw: unknown = require(nativeAddonPath());
  return assertNativeContract(raw);
}

export function loadTerminalBridge(): NativeTerminalBridge {
  const raw: unknown = require(nativeAddonPath());
  return assertTerminalContract(raw);
}
