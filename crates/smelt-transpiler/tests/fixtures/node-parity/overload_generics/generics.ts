import { purry } from "./purry.ts";

type Predicate<T> = (value: T, index: number, data: readonly T[]) => boolean;

export function dropWhile<T>(data: readonly T[], predicate: Predicate<T>): T[];
export function dropWhile<T>(predicate: Predicate<T>): (data: readonly T[]) => T[];
export function dropWhile(...args: readonly unknown[]): unknown {
  return purry(dropWhileImplementation, args);
}
const dropWhileImplementation = <T>(data: readonly T[], predicate: Predicate<T>): T[] => {
  for (const [index, item] of data.entries()) {
    if (!predicate(item, index, data)) {
      return data.slice(index);
    }
  }
  return [];
};

export function mapTo<T, U>(data: readonly T[], mapper: (value: T) => U): U[];
export function mapTo<T, U>(mapper: (value: T) => U): (data: readonly T[]) => U[];
export function mapTo(...args: readonly unknown[]): unknown {
  return purry(mapToImplementation, args);
}
const mapToImplementation = <T, U>(data: readonly T[], mapper: (value: T) => U): U[] =>
  data.map((value) => mapper(value));

export function splitWhen<T>(data: readonly T[], predicate: Predicate<T>): [T[], T[]];
export function splitWhen<T>(predicate: Predicate<T>): (data: readonly T[]) => [T[], T[]];
export function splitWhen(...args: readonly unknown[]): unknown {
  return purry(splitWhenImplementation, args);
}
function splitWhenImplementation<T>(data: readonly T[], predicate: Predicate<T>): [T[], T[]] {
  const index = data.findIndex(predicate);
  return index === -1 ? [[...data], []] : [data.slice(0, index), data.slice(index)];
}

export function inspect<T>(value: T, fn: (value: T) => void): T;
export function inspect<T>(fn: (value: T) => void): (value: T) => T;
export function inspect(...args: readonly unknown[]): unknown {
  return purry(inspectImplementation, args);
}
function inspectImplementation<T>(value: T, fn: (value: T) => void): T {
  fn(value);
  return value;
}

export function slotOf<T>(data: readonly T[], item: T): number;
export function slotOf<T>(item: T): (data: readonly T[]) => number;
export function slotOf(...args: readonly unknown[]): unknown {
  return purry(slotOfImplementation, args);
}
const slotOfImplementation = <T>(data: readonly T[], item: T): number =>
  data.filter((value) => value < item).length;

export function isSame<T>(value: T, other: T): boolean;
export function isSame<T>(other: T): (value: T) => boolean;
export function isSame(...args: readonly unknown[]): unknown {
  return purry(isSameImplementation, args);
}
function isSameImplementation<T>(value: T, other: T): boolean {
  return Object.is(value, other);
}

type Reducer<T, U> = (accumulated: U, item: T, index: number) => U;

export function fold<T, U>(data: readonly T[], reducer: Reducer<T, U>, initial: U): U;
export function fold<T, U>(reducer: Reducer<T, U>, initial: U): (data: readonly T[]) => U;
export function fold(...args: readonly unknown[]): unknown {
  return purry(foldImplementation, args);
}
const foldImplementation = <T, U>(data: readonly T[], reducer: Reducer<T, U>, initial: U): U => {
  let accumulated = initial;
  for (const [index, item] of data.entries()) {
    accumulated = reducer(accumulated, item, index);
  }
  return accumulated;
};

export function groupBy<T>(data: readonly T[], key: (item: T) => string): Record<string, T[]>;
export function groupBy<T>(key: (item: T) => string): (data: readonly T[]) => Record<string, T[]>;
export function groupBy(...args: readonly unknown[]): unknown {
  return purry(groupByImplementation, args);
}
const groupByImplementation = <T>(
  data: readonly T[],
  key: (item: T) => string,
): Record<string, T[]> => {
  const groups: Record<string, T[]> = {};
  for (const item of data) {
    (groups[key(item)] ??= []).push(item);
  }
  return groups;
};

type StepOptions = { readonly end: number; readonly step?: number };

export function steps(start: number, endOrOptions: number | StepOptions): number[];
export function steps(endOrOptions: number | StepOptions): (start: number) => number[];
export function steps(...args: readonly unknown[]): unknown {
  return purry(stepsImplementation, args);
}
function stepsImplementation(start: number, endOrOptions: number | StepOptions): number[] {
  const { end, step = 1 } = typeof endOrOptions === "number" ? { end: endOrOptions } : endOrOptions;
  const values: number[] = [];
  for (let value = start; value < end; value += step) {
    values.push(value);
  }
  return values;
}

export function shout<T extends string>(text: T): Uppercase<T>;
export function shout(): <T extends string>(text: T) => Uppercase<T>;
export function shout(...args: readonly unknown[]): unknown {
  return purry(shoutImplementation, args);
}
const shoutImplementation = <T extends string>(text: T): Uppercase<T> =>
  text.toUpperCase() as Uppercase<T>;

// Not kept: the return is a type-level name with no Rust type.
type Label<T> = T extends { id: infer Id } ? { label: Id } : never;
export function labelOf<T>(value: T): Label<T>;
export function labelOf(): <T>(value: T) => Label<T>;
export function labelOf(...args: readonly unknown[]): unknown {
  return purry(labelOfImplementation, args);
}
const labelOfImplementation = (value: { id: unknown }): unknown => ({ label: value.id });

export function joined<T extends string>(data: readonly T[], glue: string): string;
export function joined(glue: string): (data: readonly string[]) => string;
export function joined(...args: readonly unknown[]): unknown {
  return purry(joinedImplementation, args);
}
const joinedImplementation = (data: readonly string[], glue: string): string => data.join(glue);
