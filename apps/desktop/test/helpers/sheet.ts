import { KomaId, type DesktopKomaSnapshot } from "../../src/platform/contract.js";

export function makeKoma(
  id: string,
  widthKind: "fixed" | "proportional",
  widthValue: number,
  maximized = false,
): DesktopKomaSnapshot {
  return {
    id: KomaId(id),
    label: id,
    kind: "terminal",
    detail: "~/projects",
    headerPrimary: id,
    headerSecondary: "~/projects",
    widthKind,
    widthValue,
    maximized,
    komaApiEnabled: false,
  };
}
