// Two values that may be absent are `===` when they are one object, and a list is searched the same way.
interface Box { v: number }
class Dog { constructor(public age: number) {} }
function lists(a: number[] | undefined, b: number[] | undefined): boolean { return a === b; }
function listHalf(a: number[] | undefined, b: number[]): boolean { return a !== b; }
function dicts(a: Record<string, number> | null, b: Record<string, number> | null): boolean { return a === b; }
function maps(a: Map<string, number> | undefined, b: Map<string, number> | undefined): boolean { return a === b; }
function boxes(a: Box | undefined, b: Box | undefined): boolean { return a === b; }
function dogs(a: Dog | undefined, b: Dog | undefined): boolean { return a === b; }
function dates(a: Date | undefined, b: Date | undefined): boolean { return a === b; }
const l = [1], d = { a: 1 }, m = new Map([["a", 1]]), w = new Date(0), g = new Dog(1), x: Box = { v: 1 };
console.log(lists(l, l), lists(l, [1]), lists(undefined, undefined), listHalf(l, l), listHalf(l, [1]), listHalf(undefined, l));
console.log(dicts(d, d), dicts(d, { a: 1 }), dicts(null, null), maps(m, m), maps(m, new Map([["a", 1]])), maps(m, undefined));
console.log(boxes(x, x), boxes(x, { v: 1 }), dogs(g, g), dogs(g, new Dog(1)), dates(w, w), dates(w, new Date(0)));
const rows: (number[] | undefined)[] = [l, undefined];
console.log(rows.includes(l), rows.includes([1]), rows.indexOf(l), rows.indexOf([1]));
const plainRows: number[][] = [l];
console.log(plainRows.includes(l), plainRows.includes([1]), plainRows.indexOf([1]), plainRows.lastIndexOf(l), plainRows.indexOf([1], 0), plainRows.indexOf(l, 0));
const f = (): number => 1, h = (): number => 1;
const fs: ((() => number) | undefined)[] = [f, undefined];
console.log(fs.includes(f), fs.includes(h), fs.includes(undefined));
type Cell = number[] | string;
function cells(a: Cell | undefined, b: Cell | undefined): boolean { return a === b; }
console.log(cells(l, l), cells(l, [1]), cells("a", "a"), cells(undefined, "a"));
type Two = Box | number[] | string;
function twos(a: Two | undefined, b: Two | null): boolean { return a !== b; }
console.log(twos(x, x), twos(x, { v: 1 }), twos(l, l), twos(undefined, null));
function has<T>(xs: (T | undefined)[], x: T): boolean { return xs.includes(x); }
console.log(has([1, undefined], 1), has([NaN], NaN), has([x], { v: 1 }), has([x], x));
const both: (number | null | undefined)[] = [null, 3];
console.log(both.includes(undefined), both.includes(null), both.includes(3), both.includes(4));
// An optional value against a present one, in both orders, and two empty lists.
function before(a: Box | undefined, b: Box): string { return [a === b, b === a, a !== b, b !== a].join(); }
function lists2(a: number[] | null, b: number[]): string { return [a === b, b === a, a !== b, b !== a].join(); }
function hounds(a: Dog | null, b: Dog): string { return [a === b, b === a, a !== b].join(); }
const none: number[] = [];
console.log(before(x, x), before({ v: 1 }, x), before(undefined, x));
console.log(lists2(none, none), lists2([], none), lists2(null, none), lists2(l, l));
console.log(hounds(g, g), hounds(new Dog(1), g), hounds(null, g));
// A `switch` compares with `===`.
function which(a: Box | undefined): string { switch (a) { case undefined: return "none"; case x: return "x"; default: return "other"; } }
function row(a: number[] | null): string { switch (a) { case none: return "none"; case l: return "l"; case null: return "null"; default: return "other"; } }
console.log(which(x), which({ v: 1 }), which(undefined), row(none), row([]), row(l), row(null));
export {};
