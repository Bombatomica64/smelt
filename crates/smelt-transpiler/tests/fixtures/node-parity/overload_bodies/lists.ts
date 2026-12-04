import { purry } from "./purry.ts";

export function dropWhile<T>(
  data: readonly T[],
  predicate: (item: T) => boolean,
): T[];
export function dropWhile<T>(
  predicate: (item: T) => boolean,
): (data: readonly T[]) => T[];
export function dropWhile(...args: readonly unknown[]): unknown {
  return purry(dropWhileImplementation, args);
}

function dropWhileImplementation<T>(
  data: readonly T[],
  predicate: (item: T) => boolean,
): T[] {
  let index = 0;
  while (index < data.length && predicate(data[index]!)) {
    index += 1;
  }
  return data.slice(index);
}

// The implementation reads a field by a runtime key: its value is dynamic
// whatever the overload says.
export function prop(data: Record<string, unknown>, key: string): unknown;
export function prop(key: string): (data: Record<string, unknown>) => unknown;
export function prop(...args: readonly unknown[]): unknown {
  return purry(propImplementation, args);
}

const propImplementation = (
  data: Record<string, unknown>,
  key: string,
): unknown => data[key];

// Typed overloads over an implementation that takes any value: the body only
// reaches it through the erased dispatcher, so it keeps the implementation.
export function size(data: string): number;
export function size(): (data: string) => number;
export function size(...args: readonly unknown[]): unknown {
  return purry(sizeImplementation, args);
}

const sizeImplementation = (data: unknown): number => String(data).length;
