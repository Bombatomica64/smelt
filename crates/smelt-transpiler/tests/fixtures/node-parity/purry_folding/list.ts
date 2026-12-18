import { purry } from "./purry.ts";

export function partition<T, S extends T>(
  data: readonly T[],
  predicate: (value: T, index: number, data: readonly T[]) => value is S,
): [S[], T[]];
export function partition<T>(
  data: readonly T[],
  predicate: (value: T, index: number, data: readonly T[]) => boolean,
): [T[], T[]];
export function partition(...args: readonly unknown[]): unknown {
  return purry(partitionImplementation, args);
}

const partitionImplementation = <T, S extends T>(
  data: readonly T[],
  predicate: (value: T, index: number, data: readonly T[]) => value is S,
): [S[], T[]] => {
  const ret: [S[], T[]] = [[], []];
  for (const [index, item] of data.entries()) {
    if (predicate(item, index, data)) {
      ret[0].push(item);
    } else {
      ret[1].push(item);
    }
  }
  return ret;
};

export function find<T, S extends T>(
  data: readonly T[],
  predicate: (value: T, index: number) => value is S,
): S | undefined;
export function find<T>(
  data: readonly T[],
  predicate: (value: T, index: number) => boolean,
): T | undefined;
export function find(...args: readonly unknown[]): unknown {
  return purry(findImplementation, args);
}

function findImplementation<T, S extends T>(
  data: readonly T[],
  predicate: (value: T, index: number) => value is S,
): S | undefined {
  for (const [index, item] of data.entries()) {
    if (predicate(item, index)) {
      return item;
    }
  }
  return undefined;
}
