// A value and a callback that share a type parameter, called with every kind
// of value. The callee never looks at the value, so it is generic, and each
// call passes the value at its own type.
function check<T>(value: T, pred: (item: T) => unknown): boolean {
  return Boolean(pred(value));
}

console.log(check(2, (x) => x > 0), check(2, (x) => x > 5));
console.log("bool", check(true, (x) => x), check(false, (x) => x));
console.log("zero", check(0, (x) => x), check(-0, (x) => x), check(NaN, (x) => x), check(7, (x) => x));
console.log("text", check("", (x) => x), check("0", (x) => x), check("ab", (x) => x.length > 1));
console.log("object", check({ n: 0 }, (x) => x), check({ n: 0 }, (x) => x.n), check([] as number[], (x) => x));
console.log("null", check(null, (x) => x), check(null, (x) => x === null));
console.log("undefined", check(undefined, (x) => x), check(undefined, (x) => x === undefined));

const some: (number | null)[] = [0, null, 3];
console.log("maybe", some.map((item) => check(item, (x) => x)).join(), some.map((item) => check(item, (x) => x === null)).join());
const mixed: (string | number)[] = ["", "a", 0, 1];
console.log("union", mixed.map((item) => check(item, (x) => x)).join());

// State the callback captures, and the object it is handed.
let seen = 0;
const tally = { hits: 0 };
console.log("captured", check(tally, (x) => { seen += 1; x.hits += 2; return seen > 1; }), check(tally, (x) => { seen += 1; x.hits += 2; return seen > 1; }));
console.log(seen, tally.hits);
const list = [1, 2];
console.log("same", check(list, (x) => { x.push(3); return x === list; }), list.join());

// An exception leaves the callee as it was thrown.
try {
  check("bad", (x) => { throw new RangeError(`no ${x}`); });
} catch (error) {
  console.log("thrown", error instanceof RangeError, (error as Error).message);
}

// A generic function that hands its own parameter on.
function both<T>(value: T, first: (item: T) => unknown, second: (item: T) => unknown): boolean {
  return check(value, first) && check(value, second);
}
function nested<T>(items: T[], pred: (item: T) => unknown): number {
  let count = 0;
  for (const item of items) if (both(item, pred, () => 1)) count += 1;
  return count;
}
console.log("nested", both(4, (x) => x > 1, (x) => x > 3), both("", (x) => x, () => true), nested(["a", "", "b"], (x) => x), nested([0, 1, 2], (x) => x));

// The counterpart that does look at the value.
function keyCount<T>(value: T, pred: (item: T) => unknown): string {
  const keys = typeof value === "object" && value !== null ? Object.keys(value).length : -1;
  return `${keys} ${Boolean(pred(value))}`;
}
console.log("inspected", keyCount({ a: 1, b: 2 }, (x) => x.b > 1), keyCount(3, (x) => x > 5), keyCount("ab", (x) => x), keyCount(null, (x) => x));

// The same on a class and on a method with a parameter of its own.
class Bag<T> {
  constructor(private readonly items: T[]) {}
  any(pred: (item: T) => unknown): boolean {
    return this.items.some((item) => Boolean(pred(item)));
  }
  beside<U>(value: U, pred: (item: U) => unknown): boolean {
    return Boolean(pred(value)) && this.items.length > 0;
  }
}
const bag = new Bag([0, 2]);
console.log("class", bag.any((x) => x), bag.any((x) => x > 2), bag.beside("a", (s) => s.length), bag.beside("", (s) => s.length));

// A factory made at two types keeps each one's own.
function holder<T>(first: T): { get: () => T; set: (next: T) => void; is: (pred: (item: T) => unknown) => boolean } {
  let held = first;
  return { get: () => held, set: (next) => { held = next; }, is: (pred) => Boolean(pred(held)) };
}
const numbers = holder(1);
const words = holder("one");
numbers.set(numbers.get() + 1);
words.set(words.get() + "!");
console.log("factory", numbers.get(), words.get(), numbers.is((n) => n === 2), words.is((w) => w === ""));

// Stored where its type is not known, a value is still the same object.
const store: unknown[] = [];
function remember<T>(value: T): T {
  store.push(value);
  return value;
}
const point = remember({ x: 1 });
point.x = 5;
console.log("stored", store[0] === point, (store[0] as { x: number }).x, remember(3) + 1, store.length);

// A member the bound promises.
function longest<T extends { length: number }>(items: T[], pred: (item: T) => unknown): T | undefined {
  let best: T | undefined;
  for (const item of items) if (pred(item) && (best === undefined || item.length > best.length)) best = item;
  return best;
}
console.log("bound", longest(["a", "ccc", "bb"], (s) => s !== "ccc"), longest([[1], [1, 2]], (l) => l.length)?.join());

// An API that is dynamic in the source.
function dynamic(value: unknown, pred: (item: unknown) => unknown): boolean {
  return Boolean(pred(value));
}
console.log("dynamic", dynamic(0, (x) => x), dynamic("x", (x) => typeof x === "string"), dynamic({ a: 1 }, (x) => (x as { a: number }).a));

// A fallback is of its own type, whatever `T` is.
function shown<T>(value: T): string {
  return `${value ?? "none"}`;
}
function made<T>(value: T = 7 as T): T { return value; }
function pick<T>(value: T | undefined, other: string): T | string { return value ?? other; }
console.log(shown(1), shown<number | undefined>(undefined), shown<number | null>(null), shown<boolean | null>(null));
console.log(made(), made("a"), made<number>(), made<string>());
console.log(pick<number>(undefined, "x"), pick(2, "x"));
interface Slot<T> { v?: T; }
function label<T>(slot: Slot<T>): string { return `${slot.v ?? "none"}`; }
console.log(label({ v: 1 }), label<number>({}));

// A callback that is one arm of a union with `T`, and a call that pins nothing.
function applied<A>(x: A, step: A | ((a: A) => string)): A | string {
  return typeof step === "function" ? (step as any)(x) : step;
}
console.log(applied("s", (a) => a + 1), applied<string>("s", "t"), applied(3, (n) => String(n * 2)), applied(3, 4));
function wrapped<T, U, V>(value: T, wrapper: (value: T, ...args: U[]) => V): (...args: U[]) => V {
  return function (...args: any[]): any { return (wrapper as any)(value, ...args); };
}
function twice<Q>(value: Q): string { return wrapped(value, (head: Q, ...rest: number[]) => `${String(head)}:${rest.length}`)(1, 2); }
console.log(twice("y"), twice(4));

// Which absent value a `T` holds, told to a function whose call pins nothing.
function spaced<T>(value: T, count: number): (T | number | undefined)[] { return [value, undefined, count]; }
function again<Q>(value: Q): (Q | number | undefined)[] { return spaced(value, 3); }
function told(one: string | null, many: (string | null)[]): void {
  console.log(spaced(one, 1), again(one), spaced(many, 2), again(many));
}
told(null, ["a", null]);
told("b", []);
