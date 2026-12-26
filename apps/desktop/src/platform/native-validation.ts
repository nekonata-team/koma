import type { tags } from "typia";
import { isObjectRecord } from "../shared/record.js";

// Array.every skips holes. A Rust Vec never has missing elements.
type DenseArray = tags.TagBase<{
  target: "array";
  kind: "dense";
  value: true;
  validate: "!$input.includes(undefined)";
}>;

export type NativeValue<T> = T extends string | Uint8Array
  ? T
  : T extends (infer E)[]
    ? NativeValue<E>[] & DenseArray
    : T extends object
      ? { [K in keyof T]: NativeValue<T[K]> }
      : T;
export type NativeArgs<A extends unknown[]> = { [K in keyof A]: NativeValue<A[K]> };
type Guard<T> = (value: unknown) => value is T;

function checkedResult<T>(name: string, value: unknown, check: Guard<T>): T {
  if (!check(value)) throw new TypeError(`Invalid native result from ${name}`);
  return value;
}

export function bindNative(candidate: unknown, terminal: boolean) {
  if (!isObjectRecord(candidate)) throw new TypeError("Native addon did not export an object");
  return function method<A extends unknown[], T>(
    name: string,
    accepts: Guard<A>,
    result: Guard<T>,
  ) {
    const fn = candidate[name];
    if (typeof fn !== "function") {
      throw new TypeError(
        `Native addon missing required ${terminal ? "terminal " : ""}export '${name}'`,
      );
    }
    return (...args: A): T => {
      if (!accepts(args)) throw new TypeError(`Invalid native arguments for ${name}`);
      const value: unknown = Reflect.apply(fn, candidate, args);
      return checkedResult(name, value, result);
    };
  };
}

export function checkAsync<A extends unknown[], T>(
  name: string,
  call: (...args: A) => Promise<unknown>,
  check: Guard<T>,
) {
  return (...args: A) => call(...args).then((value) => checkedResult(name, value, check));
}
