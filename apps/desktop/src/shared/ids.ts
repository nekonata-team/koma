declare const komaIdBrand: unique symbol;
declare const sheetIdBrand: unique symbol;

export type KomaId = string & { readonly [komaIdBrand]: true };
export type SheetId = string & { readonly [sheetIdBrand]: true };

const MAX_KOMA_ID_LEN = 64;
const KOMA_ID_PATTERN = /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/;

export function isValidKomaId(value: string): value is KomaId {
  return value.length > 0 && value.length <= MAX_KOMA_ID_LEN && KOMA_ID_PATTERN.test(value);
}

export function parseKomaId(raw: unknown, context?: string): KomaId {
  if (typeof raw !== "string") {
    throw new Error(context ? `${context} must be a string` : "KomaId must be a string");
  }
  const trimmed = raw.trim();
  if (!isValidKomaId(trimmed)) {
    throw new Error(context ? `invalid KomaId format in ${context}` : "invalid KomaId format");
  }
  return trimmed;
}

function isKomaIdBrand(_value: string): _value is KomaId {
  return true;
}

function isSheetIdBrand(_value: string): _value is SheetId {
  return true;
}

export function KomaId(value: string): KomaId {
  if (!isKomaIdBrand(value)) {
    throw new Error("Unreachable");
  }
  return value;
}

export function SheetId(value: string): SheetId {
  if (!isSheetIdBrand(value)) {
    throw new Error("Unreachable");
  }
  return value;
}
