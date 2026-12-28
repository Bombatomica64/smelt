import { count } from "./extend.ts";
import { each, report } from "./use.ts";

declare global {
  interface Array<T> {
    readonly second: T | undefined;
    count(): number;
    tail(n?: number): T[];
    before(x: T): T[];
    last(): T | undefined;
    put(...items: T[]): number;
    swap(): void;
    cut(from: number, to?: number): T[];
    at2(i: number): T | undefined;
    isEmpty(): boolean;
    five(): number;
  }
  interface String { cap(): string }
  interface Number { clamp(lo: number, hi: number): number }
  interface Date { day(): number }
  interface RegExp { hits(text: string): boolean }
  interface Set<T> { addAll(...values: T[]): this }
  interface Map<K, V> { getOr(key: K, fallback: V): V; toJSON(): [K, V][] }
  interface Promise<T> { tap(f: (value: T) => void): Promise<T> }
}

Array.prototype.last = function <T>(this: T[]) { return this[this.length - 1]; };
Array.prototype.put = function (...items) { this.push(...items); return this.length; };
Array.prototype.swap = function () { const a = this[0]; this[0] = this[1]; this[1] = a; };
Array.prototype.cut ??= function (from, to = 2) { return this.slice(from, to); };
if (typeof Array.prototype.at2 !== "function") {
  Array.prototype.at2 = function (i) { return this[i < 0 ? this.length + i : i]; };
}
if (!("isEmpty" in [])) Array.prototype.isEmpty = function () { return this.length === 0; };
if (!String.prototype.trimStart) { String.prototype.trimStart = function () { return "never"; }; }
String.prototype.cap = function () { return this.charAt(0).toUpperCase() + this.slice(1); };
Number.prototype.clamp = function (lo, hi) { return Math.min(hi, Math.max(lo, +this)); };
Date.prototype.day = function () { return this.getUTCDate(); };
RegExp.prototype.hits = function (text) { return this.test(text); };
Set.prototype.addAll = function (...values) { for (const x of values) this.add(x); return this; };
Map.prototype.getOr = function (key, fallback) { return this.has(key) ? this.get(key)! : fallback; };
Promise.prototype.tap = function (f) { console.log(typeof f); return this; };

// The type of the receiver, and what the interface says of the rest.
console.log([1, 2, 3].last(), ["a"].last(), ([] as string[]).last() ?? "none");
console.log([1, 2, 3].sum(), [1, 2, 3].chunk(2), count(), each([[1, 2], [3]]));
const xs = [1, 2, 3];
console.log(xs.put(4, 5), xs.cut(1), xs.cut(1, 4), xs.at2(-1), [].isEmpty());
xs.swap();
console.log(xs, xs["cut"](0, 1));
console.log("abc".cap(), (15).clamp(0, 10), ["ab", "cd"].map((s) => s.cap()), "  x".trimStart());
console.log(new Date(0).day(), /a/.hits("cat"), new Set([1]).addAll(2, 3).size);
console.log(new Map([["a", 1]]).getOr("b", 7), await Promise.resolve(3).tap(() => {}));

// What returns `this` returns the same object.
const set = new Set(["a"]);
const same = set.addAll("b");
same.add("c");
console.log(set.size, set === same);

// A getter, a function's own member, and a type parameter.
console.log([7, 8].first, ([] as string[]).first, (() => 1).tagged(), report(["x", "y"]));

// A class of the program has its own, and one that extends nothing has none.
class Stack { constructor(private items: string[]) {} last() { return "own " + this.items.last(); } }
const tops: { last(): unknown }[] = [new Stack(["p", "q"]), { last: () => 0 }];
console.log(new Stack(["z"]).last(), tops.map((top) => top.last()));

// Behind a question mark, and after a test.
const maybe: number[] | undefined = count() > 100 ? [1] : undefined;
console.log(maybe?.sum(), maybe?.first, [3]?.sum());
const mixed: string | number[] = count() > 100 ? "s" : [1, 2];
console.log(typeof mixed === "string" ? mixed : mixed.sum());

// One that takes the place of the built-in's own.
Array.prototype.map = function <T, U>(this: T[], f: (v: T, i: number, a: T[]) => U): U[] {
  const out: U[] = [];
  for (let i = 0; i < this.length; i++) out.push(f(this[i], i, this));
  console.log("mapped", out.length);
  return out;
};
Map.prototype.has = function (key) { return [...this.keys()].includes(key); };
const keep = String.prototype.trim;
String.prototype.trim = function () { return "<" + keep.call(this) + ">"; };
console.log([1, 2].map((x) => x + 1), ["a"].map((x) => x + "!"), " a ".trim(), new Map([[1, "x"]]).has(1));

// `JSON.stringify` asks for this one.
Map.prototype.toJSON = function () { return [...this]; };
console.log(JSON.stringify({ m: new Map([["k", 1]]) }));

// Several at once.
Object.assign(Array.prototype, {
  count(this: unknown[]) { return this.length; },
  before: function <T>(this: T[], x: T) { return [x, ...this]; },
});
Object.defineProperties(Array.prototype, {
  five: { value: function () { return 5; } },
  second: { get: function <T>(this: T[]) { return this[1]; } },
});
console.log(xs.count(), xs.before(0), xs.five(), xs.second, ["p"].second ?? "no second");

// A default that reads the receiver.
Array.prototype.tail = function <T>(this: T[], n = this.length - 1) { return this.slice(this.length - n); };
console.log(xs.tail(), xs.tail(2));
