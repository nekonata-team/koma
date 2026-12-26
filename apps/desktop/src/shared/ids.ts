declare const komaIdBrand: unique symbol;
declare const sheetIdBrand: unique symbol;

export type KomaId = string & { readonly [komaIdBrand]: true };
export type SheetId = string & { readonly [sheetIdBrand]: true };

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
