import { isObjectRecord } from "../shared/record.js";

type Check = (value: unknown) => boolean;
type Guard<T> = (value: unknown) => value is T;

export function arrayOf<T>(value: unknown, check: Guard<T>): value is T[] {
  if (!Array.isArray(value)) return false;
  for (const item of value) if (!check(item)) return false;
  return true;
}

function checkedResult<T>(name: string, value: unknown, check: Guard<T>): T {
  if (!check(value)) throw new TypeError(`Invalid native result from ${name}`);
  return value;
}

export function bindNative(candidate: unknown, terminal: boolean) {
  if (!isObjectRecord(candidate)) throw new TypeError("Native addon did not export an object");
  return function method<T>(name: string, required: number, checks: Check[], result: Guard<T>) {
    const fn = candidate[name];
    if (typeof fn !== "function") {
      throw new TypeError(
        `Native addon missing required ${terminal ? "terminal " : ""}export '${name}'`,
      );
    }
    return (...args: unknown[]): T => {
      if (args.length < required || args.length > checks.length) {
        throw new TypeError(`Invalid native argument count for ${name}`);
      }
      for (const [index, check] of checks.entries()) {
        if (!check(args[index]))
          throw new TypeError(`Invalid native argument ${index + 1} for ${name}`);
      }
      const value: unknown = Reflect.apply(fn, candidate, args);
      return checkedResult(name, value, result);
    };
  };
}

export function checkAsync<T>(
  name: string,
  call: (...args: unknown[]) => Promise<unknown>,
  check: Guard<T>,
) {
  return (...args: unknown[]) => call(...args).then((value) => checkedResult(name, value, check));
}
