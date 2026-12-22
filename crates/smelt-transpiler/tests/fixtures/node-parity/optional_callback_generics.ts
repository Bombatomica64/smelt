// A generic function keeps its `T` when an optional callback spells it, and
// when it answers `null` or `undefined` for an absent `T`.
function first<T>(items: T[], pred?: (item: T) => boolean): T | null {
  for (const item of items) {
    if (pred === undefined || pred(item)) {
      return item;
    }
  }
  return null;
}

function firstOrNull<T>(items: T[], pred: ((item: T) => boolean) | null): T | undefined {
  for (const item of items) {
    if (pred === null || pred(item)) {
      return item;
    }
  }
  return undefined;
}

function either<T>(items: T[], pred?: ((item: T) => boolean) | null): string {
  if (pred === undefined) {
    return 'undefined';
  }
  if (pred === null) {
    return 'null';
  }
  let count = 0;
  for (const item of items) {
    if (pred(item)) {
      count += 1;
    }
  }
  return String(count);
}

function forwarded<T>(items: T[], pred?: (item: T) => boolean): T | null {
  return first(items, pred);
}

function convert<T, U>(items: T[], change: ((item: T) => U) | undefined, other: U[]): U[] {
  return change === undefined ? other : items.map((item) => change(item));
}

function mapped<T, U>(items: T[], change: ((item: T) => U) | undefined): U[] {
  return change === undefined ? [] : items.map((item) => change(item));
}

function maybe<T, U>(items: T[], change?: (item: T) => U): number {
  return change === undefined ? -1 : items.map((item) => change(item)).length;
}

function lastOr<T>(items: T[], other?: T): T | undefined {
  return items.length === 0 ? other : items[items.length - 1];
}

function found<T>(items: T[], pred: (item: T) => boolean): T | null {
  let result: T | null = null;
  for (const item of items) {
    if (pred(item)) {
      result = item;
    }
  }
  return result;
}

// `null` stored where the type says `undefined` is still `null`, which an
// `Option<T>` could not say: this one keeps the erased carrier.
function early<T>(items: T[]): T | undefined {
  if (items.length === 0) {
    return null!;
  }
  return items[0];
}

// `null` given where only `undefined` is absent is a present value.
function wrap<T>(value?: T): (T | undefined)[] {
  return [value];
}

function tell<T>(value: T | undefined, say: (item: T | undefined) => string): string {
  return say(value);
}

function nullable(value: number): number | null {
  return value > 0 ? value : null;
}

function picky(value: number): boolean {
  if (value > 2) {
    throw new Error(`too large: ${value}`);
  }
  return value === 9;
}

function choose(on: boolean): ((value: number) => boolean) | undefined {
  return on ? (value) => value > 1 : undefined;
}

class Bag<T> {
  constructor(private readonly items: T[]) {}

  first(pred?: (item: T) => boolean): T | null {
    for (const item of this.items) {
      if (pred === undefined || pred(item)) {
        return item;
      }
    }
    return null;
  }

  map<U>(change?: (item: T) => U, other?: U[]): U[] {
    return change === undefined ? (other ?? []) : this.items.map((item) => change(item));
  }

  static pick<V>(items: V[], pred?: (item: V) => boolean): V | null {
    for (const item of items) {
      if (pred === undefined || pred(item)) {
        return item;
      }
    }
    return null;
  }
}

const later: Array<() => number> = [];

function keep<T>(items: T[], pred?: (item: T) => boolean): void {
  later.push(() => (pred === undefined ? 0 : items.filter((item) => pred(item)).length));
}

function same<T>(left?: (item: T) => T, right?: (item: T) => T): boolean {
  return left === right;
}

function identity(value: number): number {
  return value;
}

function main(): void {
  console.log(first([1, 2, 3], (value) => value > 1));
  console.log(first([1, 2, 3], (value) => value > 7), first([1, 2], (value) => value > 7) === null);
  console.log(first(['a', 'b']), first(['a', 'b'], undefined));
  console.log(first(['a', 'b'], (text) => text === 'b'));
  console.log(firstOrNull([2.5], null), firstOrNull(['a'], (text) => text === 'z') === undefined);
  console.log(either([1, 2]), either(['a'], null), either([1, 2], (value) => value > 1), either(['a'], undefined));
  console.log(forwarded([1, 2, 3], (value) => value === 3), forwarded(['x']));
  console.log(first([1, 2, 3], choose(true)), first([1, 2, 3], choose(false)));
  console.log(convert([1, 2], (value) => `${value}!`, ['none']), convert([1, 2], undefined, ['none']));
  console.log(mapped([1, 2], (value) => value > 1));
  console.log(maybe([1, 2], (value) => String(value)), maybe(['a']));
  console.log(lastOr([1, 2]), lastOr(['a'], 'b'), lastOr([], 4));
  console.log(found([1, 2, 3], (value) => value < 3), found(['a'], (text) => text === 'z'));
  console.log(first([null, 1]), first<number | null>([null], () => false) === null);
  const none: number[] = [];
  console.log(early(none) ?? 5, early([1]) ?? 5);
  console.log(wrap(nullable(0)).length, wrap(nullable(0))[0] === null, wrap(nullable(1)));
  console.log(tell(nullable(0), (item) => (item === null ? 'null' : item === undefined ? 'undefined' : 'present')));
  const typed: string[] = mapped([1], undefined);
  console.log(typed.concat(['x']));
  const bag = new Bag([1, 2, 3]);
  console.log(bag.first(), bag.first((value) => value > 1), bag.first((value) => value > 5));
  console.log(bag.map((value) => `${value}`), bag.map(undefined, ['q']), bag.map((value) => value > 1));
  console.log(Bag.pick([1, 2], (value) => value > 1), Bag.pick(['a']), Bag.pick(['a'], undefined));
  keep([1, 2, 3], (value) => value > 1);
  keep(['a']);
  console.log(later.map((count) => count()));
  console.log(same(identity, identity), same(identity, undefined), same<number>());
  try {
    console.log(first([1, 2, 3], picky));
  } catch (error) {
    console.log('caught', (error as Error).message);
  }
}

main();
