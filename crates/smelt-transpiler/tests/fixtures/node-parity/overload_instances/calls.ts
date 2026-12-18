import { purry } from "./purry.ts";

// The overload claims `bigint` for a bigint list; an empty one returns the
// number the loop started from, which no body claiming `bigint` may return.
type Sum<T extends readonly bigint[] | readonly number[]> = T[number] extends bigint
  ? bigint
  : number;

export function sum<T extends readonly bigint[] | readonly number[]>(data: T): Sum<T>;
export function sum(): <T extends readonly bigint[] | readonly number[]>(data: T) => Sum<T>;
export function sum(...args: readonly unknown[]): unknown {
  return purry(sumImplementation, args);
}

function sumImplementation<T extends readonly bigint[] | readonly number[]>(data: T): T[number] {
  let out = typeof data[0] === "bigint" ? 0n : 0;
  for (const value of data) {
    // @ts-expect-error [ts2365] -- all elements have one type
    out += value;
  }
  return out;
}

// Recursion: the body calls another overload of itself.
export function total(values: readonly number[]): number;
export function total(values: readonly number[], from: number): number;
export function total(...args: readonly unknown[]): unknown {
  const values = args[0] as readonly number[];
  const from = args.length === 2 ? (args[1] as number) : 0;
  if (from >= values.length) {
    return 0;
  }
  return values[from]! + total(values, from + 1);
}

// Generic functions called inside one another's arguments.
export function pairOf<A, B>(first: A, second: B): [A, B];
export function pairOf<B>(second: B): <A>(first: A) => [A, B];
export function pairOf(...args: readonly unknown[]): unknown {
  return purry(pairOfImplementation, args);
}

const pairOfImplementation = <A, B>(first: A, second: B): [A, B] => [first, second];

export function mapTo<T, U>(data: readonly T[], mapper: (item: T) => U): U[];
export function mapTo<T, U>(mapper: (item: T) => U): (data: readonly T[]) => U[];
export function mapTo(...args: readonly unknown[]): unknown {
  return purry(mapToImplementation, args);
}

function mapToImplementation<T, U>(data: readonly T[], mapper: (item: T) => U): U[] {
  const out: U[] = [];
  for (const item of data) {
    out.push(mapper(item));
  }
  return out;
}

// The accumulator and the data come last: only the callback names `T`.
export function fold<T, U>(data: readonly T[], step: (acc: U, item: T) => U, initial: U): U;
export function fold<T, U>(step: (acc: U, item: T) => U, initial: U): (data: readonly T[]) => U;
export function fold(...args: readonly unknown[]): unknown {
  return purry(foldImplementation, args);
}

function foldImplementation<T, U>(
  data: readonly T[],
  step: (acc: U, item: T) => U,
  initial: U,
): U {
  let acc = initial;
  for (const item of data) {
    acc = step(acc, item);
  }
  return acc;
}

type Enumerable<T> = ArrayLike<T> | Iterable<T>;

export function count<T>(items: Enumerable<T>): number;
export function count(): <T>(items: Enumerable<T>) => number;
export function count(...args: readonly unknown[]): unknown {
  return purry(countImplementation, args);
}

const countImplementation = <T>(items: Enumerable<T>): number =>
  "length" in items ? items.length : [...items].length;

export function without<T>(data: readonly T[], other: readonly T[]): T[];
export function without<T>(other: readonly T[]): (data: readonly T[]) => T[];
export function without(...args: readonly unknown[]): unknown {
  return purry(withoutImplementation, args);
}

const withoutImplementation = <T>(data: readonly T[], other: readonly T[]): T[] =>
  data.filter((item) => !other.includes(item));

export function isSame<T>(data: T, other: T): boolean;
export function isSame<T>(other: T): (data: T) => boolean;
export function isSame(...args: readonly unknown[]): unknown {
  return purry(isSameImplementation, args);
}

const isSameImplementation = <T>(data: T, other: T): boolean => data === other;

// A returned function that takes whatever else its caller passes.
export function guarded<T, Extra extends unknown[], R>(
  data: T,
  when: (data: T, ...extra: Extra) => boolean,
  then: (data: T, ...extra: Extra) => R,
  ...extra: Extra
): R | undefined;
export function guarded<T, Extra extends unknown[], R>(
  when: (data: T, ...extra: Extra) => boolean,
  then: (data: T, ...extra: Extra) => R,
): (data: T, ...extra: Extra) => R | undefined;
export function guarded(...args: readonly unknown[]): unknown {
  if (args.length === 2) {
    const [when, then] = args as [(...a: unknown[]) => boolean, (...a: unknown[]) => unknown];
    return (...rest: unknown[]) => (when(...rest) ? then(...rest) : undefined);
  }
  const [data, when, then, ...extra] = args as [
    unknown,
    (...a: unknown[]) => boolean,
    (...a: unknown[]) => unknown,
    ...unknown[],
  ];
  return when(data, ...extra) ? then(data, ...extra) : undefined;
}

// Checks of an `unknown` that the types of a call already settle.
export function isBlank<T>(data: T | ""): data is "";
export function isBlank(data: unknown): boolean;
export function isBlank(data: unknown): boolean {
  if (data === undefined || data === "") {
    return true;
  }
  return typeof data === "object" && data !== null && Object.keys(data).length === 0;
}

// An implementation that can answer `undefined` behind an overload that does not say so.
export function largest(values: readonly number[]): number;
export function largest<T>(values: readonly T[], score: (value: T) => number): T;
export function largest<T>(values: readonly T[], score?: (value: T) => number): T | undefined {
  let best: T | undefined;
  let top = -Infinity;
  for (const value of values) {
    const now = score ? score(value) : Number(value);
    if (now > top) {
      top = now;
      best = value;
    }
  }
  return best;
}

// The same with the missing value behind a type parameter no argument names.
export async function foldAsync<T>(values: readonly T[], step: (a: T, b: T) => Promise<T>): Promise<T>;
export async function foldAsync<T, U>(values: readonly T[], step: (a: U, b: T) => Promise<U>, initial: U): Promise<U>;
export async function foldAsync<T, U>(values: readonly T[], step: (a: U, b: T) => Promise<U>, initial?: U): Promise<U> {
  let start = 0;
  let acc = initial as U;
  if (arguments.length < 3) {
    acc = values[0] as unknown as U;
    start = 1;
  }
  for (let i = start; i < values.length; i++) acc = await step(acc, values[i]!);
  return acc;
}
