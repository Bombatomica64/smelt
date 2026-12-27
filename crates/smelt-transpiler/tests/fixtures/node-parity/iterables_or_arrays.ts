function lengthOf<T>(items: Iterable<T> | readonly T[]): number { return "length" in items ? (items as readonly T[]).length : [...items].length; }
function texts<T>(items: Iterable<T>): string { return [...items].map((item) => String(item)).join("|"); }
function sum(items: Iterable<number>): number { let total = 0; for (const item of items) total += item; return total; }
function curry(): <T>(items: Iterable<T> | readonly T[]) => number { return (items) => lengthOf(items); }
class Range implements Iterable<number> {
  constructor(private from: number, private to: number) {}
  *[Symbol.iterator](): Iterator<number> { for (let at = this.from; at < this.to; at++) yield at; }
}
const literal = { *[Symbol.iterator]() { yield 0; yield 1; yield 2; } };
const named = { label: "x", *[Symbol.iterator](): Generator<string> { yield "a"; yield "b"; } };
console.log("literal", lengthOf(literal), texts(literal), sum(literal), curry()(literal));
console.log("named", lengthOf(named), texts(named), curry()(named), named.label);
console.log("class", lengthOf(new Range(1, 5)), texts(new Range(1, 5)), sum(new Range(1, 5)), curry()(new Range(0, 2)));
const wide: Iterable<number> = literal;
console.log("wide", [...wide].length, sum(wide), Array.from(literal).length, new Set(literal).size);
function* made(): Generator<number> { yield 5; yield 6; }
const viaText: <T>(items: Iterable<T>) => string = (() => <T>(items: Iterable<T>) => texts(items))();
const viaSum: (items: Iterable<number>) => number = (() => (items: Iterable<number>) => sum(items))();
console.log("values", viaText("a\u{1F600}c"), viaText(new Set([1, 2])), viaText(new Map([["k", 1]])), viaText(made()), viaText(new Uint8Array([7, 8])), viaText([3, 4]), viaText(literal), viaText(new Range(1, 3)));
console.log("numbers", viaSum(new Set([1, 2])), viaSum(made()), viaSum(new Uint8Array([7, 8])), viaSum([3, 4]), viaSum(literal), viaSum(new Range(1, 4)));
function list(): <T>(items: Iterable<T> | readonly T[]) => string { return (items) => [...items].map((item) => String(item)).join("|"); }
console.log("lists", list()("a\u{1F600}c"), list()(new Set([1, 2])), list()(new Map([["k", 1]])), list()(made()), list()(new Uint8Array([7, 8])), list()([3, 4]), list()(literal), list()(named), list()(new Range(1, 3)));
function total(): (items: Iterable<number> | readonly number[]) => number { return (items) => { let sum = 0; for (const item of items) sum += item; return sum; }; }
console.log("totals", total()(new Set([1, 2])), total()(made()), total()(new Uint8Array([7, 8])), total()([3, 4]), total()(literal), total()(new Range(1, 4)));
export {};
