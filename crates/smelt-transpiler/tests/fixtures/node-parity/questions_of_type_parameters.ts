// What a function asks of the values of its type parameter, when the answer is
// a truth, a number or a text of its own.
function less<T>(left: T, right: T): boolean {
  return left < right;
}

function atLeast<T>(left: T, right: T | undefined): boolean {
  return left >= right!;
}

function compare<T>(left: T, right: T): number {
  return left < right ? -1 : left > right ? 1 : 0;
}

function same<T>(left: T, right: T): boolean {
  return left === right;
}

// No type parameter stands for a function value.
function sameFunction<T>(left: T, right: T): boolean {
  return left === right;
}

function functionTag<T>(value: T): string {
  return Object.prototype.toString.call(value);
}

function differs<T>(left: T, right: T): boolean {
  return left !== right;
}

function looselySame<T>(left: T, right: T): boolean {
  return left == right;
}

function sameValue<T>(left: T, right: T): boolean {
  return Object.is(left, right);
}

function isThatOne<T, U>(left: T, right: U): boolean {
  return (left as unknown) === right;
}

function kindOfNumber<T>(value: T): boolean[] {
  return [
    Number.isNaN(value),
    Number.isFinite(value),
    Number.isInteger(value),
    Number.isSafeInteger(value),
  ];
}

function tagOf<T>(value: T): string {
  return Object.prototype.toString.call(value);
}

function asNumber<T>(value: T): number {
  return Number(value);
}

class Shape {
  name = "shape";
}

function classesOf<T>(value: T): boolean[] {
  return [value instanceof Date, value instanceof Error, value instanceof Map, value instanceof Shape];
}

function slotOf<T>(item: T): (data: readonly T[]) => number {
  return (data) => data.filter((value) => value < item).length;
}

function cutoff<T>(items: readonly T[], below: (value: T) => boolean): number {
  let low = 0;
  let high = items.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (below(items[middle]!)) low = middle + 1;
    else high = middle;
  }
  return high;
}

function sortedSlot<T>(items: readonly T[], item: T): number {
  return cutoff(items, (value) => value < item);
}

function orElse<T, D>(value: T | null | undefined, fallback: D): T | D {
  if (value == null || Number.isNaN(value)) return fallback;
  return value;
}

function firstSlot<T>(items: readonly T[], item: T): number {
  for (let at = 0; at < items.length; at++) {
    if (items[at] === item) return at;
  }
  return -1;
}

// What is left of a `T` after the first test is cloned as an object.
function copyOf<T>(value: T): T {
  if (typeof value !== "object" || value === null) return structuredClone(value);
  if (!Array.isArray(value)) return structuredClone(value);
  return value;
}

// Past the end there is no element: `undefined` is less than nothing.
function pastTheEnd<T>(items: readonly T[], item: T): boolean[] {
  const missing = items[items.length];
  return [missing < item, missing > item, items[items.length] >= item, Number.isNaN(missing)];
}

function missingIs<T>(items: readonly T[], other: readonly T[]): boolean {
  return items[items.length] === other[other.length];
}

// Each question asked changes the object, which is the caller's.
class Counter {
  asked = 0;
  valueOf(): number {
    this.asked += 1;
    return this.asked;
  }
}

console.log(less(1, 2), less("b", "a"), less("10", "9"), less(10, 9), less(true, false));
console.log(less(2n, 10n), less(NaN, 1), less(new Date(1), new Date(2)));
console.log(atLeast(1, undefined), atLeast(3, 3), atLeast("b", "a"));
console.log(compare(1, 2), compare("b", "a"), compare(0, -0));

const counter = new Counter();
const other = new Counter();
console.log(less(counter, other), counter.asked, other.asked);
console.log(compare(counter, counter), counter.asked);
// A record of functions stands for no type parameter, so `atLeast` is asked.
console.log(asNumber(counter), counter.asked, atLeast({ valueOf: () => 2 }, { valueOf: () => 1 }));

const list = [1];
const record = { a: 1 };
const map = new Map([["a", 1]]);
const set = new Set([1]);
const date = new Date(5);
const shape = new Shape();
const step = (): number => 1;
console.log(same(list, list), same([1], [1]), same(record, record), same(record, { a: 1 }));
console.log(same(map, map), same(set, set), same(date, date), same(date, new Date(5)));
console.log(same(shape, shape), same(shape, new Shape()), sameFunction(step, step), same(counter, counter));
console.log(same(1, 1), same("a", "a"), same(NaN, NaN), same(0, -0), same(1n, 1n), same(null, null));
console.log(differs(list, list), differs(list, [1]), differs("a", "b"), differs(NaN, NaN));
console.log(looselySame(list, list), looselySame(1, 1), looselySame<unknown>("1", 1));
console.log(looselySame<unknown>(null, undefined));
console.log(sameValue(NaN, NaN), sameValue(0, -0), sameValue(list, list), sameValue([1], [1]));
console.log(isThatOne(1, "1"), isThatOne("a", "a"), isThatOne(list, list), isThatOne(undefined, null));

console.log(kindOfNumber(NaN), kindOfNumber(1.5), kindOfNumber(2 ** 60), kindOfNumber("1"));
console.log(kindOfNumber(undefined), kindOfNumber(list), kindOfNumber(3n));
console.log(tagOf(list), tagOf(record), tagOf(map), tagOf(date), functionTag(step), tagOf(1), tagOf("a"));
console.log(tagOf(null), tagOf(undefined), tagOf(shape), tagOf(true), tagOf(1n), tagOf(new Error("x")));
console.log(asNumber("12"), asNumber(true), asNumber(date), asNumber("x"), asNumber(null));
console.log(classesOf(date), classesOf(new TypeError("x")), classesOf(map), classesOf(shape));
console.log(classesOf(record), classesOf(1));

console.log(slotOf(5)([10, 2, 3]), slotOf("b")(["a", "b", "c"]));
console.log(sortedSlot([10, 20, 30], 25), sortedSlot(["a", "c"], "b"), sortedSlot([], 1));
console.log(orElse(NaN, 1), orElse(null, "d"), orElse(0, 1), orElse("", "d"), orElse(list, 0) === list);
console.log(firstSlot([[1], list], list), firstSlot(["a", "b"], "b"), firstSlot([NaN], NaN));
const original = { x: [1] };
const copied = copyOf(original);
copied.x.push(2);
console.log(original, copied, copyOf(list) === list, copyOf(3), copyOf(null), copyOf(date).getTime());
console.log(pastTheEnd([1, 2], 5), pastTheEnd([-1], -5), missingIs([1], [2]), missingIs(["a"], ["b"]));
