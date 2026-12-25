// A list parameter takes whatever iterates, called with a type or without one.
type Untyped = (...args: any[]) => any;
type Enumerable<T> = ArrayLike<T> | Iterable<T>;

const count = <T>(items: Enumerable<T>): number => ("length" in items ? items.length : [...items].length);
const joined = <T>(items: Iterable<T>): string => [...items].map((item) => String(item)).join("|");
const joinedOrNone = <T>(items?: Iterable<T>): string => (items === undefined ? "none" : joined(items));
const total = (items: Iterable<number>): number => { let sum = 0; for (const item of items) sum += item; return sum; };

function call(run: Untyped, ...args: readonly unknown[]): unknown { return run(...args); }
function curried(run: Untyped): (value: unknown) => unknown { return (value) => call(run, value); }
function pipe(value: unknown, ...steps: ((value: unknown) => unknown)[]): unknown {
  let now = value;
  for (const step of steps) now = step(now);
  return now;
}

const iterable = { *[Symbol.iterator]() { yield 0; yield 1; yield 2; yield 3; } };
function* generated(): Generator<number> { yield 4; yield 5; }
const byHand = {
  [Symbol.iterator](): Iterator<number> {
    let at = 0;
    return { next: () => (at < 3 ? { done: false, value: at++ } : { done: true, value: undefined }) };
  },
};

console.log("iterator", pipe(iterable, curried(count)), pipe(iterable, curried(joined)), pipe(iterable, curried(total)));
console.log("again", pipe(iterable, curried(joinedOrNone)), pipe(undefined, curried(joinedOrNone)));
console.log("generator", pipe(generated(), curried(joined)), pipe(generated(), curried(total)));
console.log("by hand", pipe(byHand, curried(joined)), pipe(byHand, curried(total)));
console.log("text", pipe("a\u{1F600}c", curried(joined)), pipe("", curried(joined)));
console.log("set", pipe(new Set([1, 2, 3]), curried(joined)), pipe(new Set([1, 2, 3]), curried(total)), pipe(new Set(["x"]), curried(count)));
console.log("map", pipe(new Map([["k", 1], ["l", 2]]), curried(joined)), pipe(new Map([["k", 1]]), curried(count)));
console.log("bytes", pipe(new Uint8Array([7, 8]), curried(joined)), pipe(new Float64Array([1.5, 2]), curried(total)), pipe(new Uint8Array(5), curried(count)));
console.log("list", pipe([1, 2], curried(joined)), pipe([1, 2], curried(total)), pipe([], curried(count)));
