/** A deep copy: every object of the result is a new one. */
function copy(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(copy);
  if (typeof value === "object" && value !== null) {
    const out: Record<string, unknown> = {};
    for (const [key, held] of Object.entries(value)) out[key] = copy(held);
    return out;
  }
  return value;
}
export function clone<T>(value: T): T;
export function clone(...args: readonly unknown[]): unknown {
  return copy(args[0]);
}

type Entries<T> = { [K in keyof T]-?: [K, T[K]] }[keyof T][];
export function entries<T extends Record<string, unknown>>(data: T): Entries<T> {
  return Object.entries(data) as Entries<T>;
}

export function find<T>(data: readonly T[], test: (item: T) => boolean): T | undefined {
  for (const item of data) if (test(item)) return item;
  return undefined;
}

export function defaultTo<T, F extends T | null | undefined>(data: T, fallback: F): NonNullable<T> | F {
  return (data ?? fallback) as NonNullable<T> | F;
}
