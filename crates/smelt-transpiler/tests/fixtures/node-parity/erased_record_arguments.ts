// Functions that compare two values of `T` read records of it.
interface Maybe<T> { v?: T }
interface Pair<T> { a: T; b: T }
interface Holder<T> { v?: T | null }
interface List<T> { items: T[] }
class Cell<T> { constructor(value: T) { this.value = value; } value: T; get(): T { return this.value; } }
function eqv<T>(h: Maybe<T>, a: T, b: T): boolean { return a === b && h.v !== undefined; }
function twins<T>(p: Pair<T>): boolean { return p.a === p.b; }
function held<T>(h: Holder<T>, x: T): string { return h.v === x ? "same" : h.v === null ? "null" : h.v === undefined ? "missing" : "other"; }
function has<T>(l: List<T>, x: T): number { let n = 0; for (const item of l.items) { if (item === x) { n++; } } return n; }
function maybe<T>(h: Maybe<T> | undefined, a: T, b: T): boolean { return h === undefined || a === b; }
const h: Maybe<number> = { v: 3 };
console.log(eqv(h, 3, 3), eqv({ v: 3 }, 3, 3), eqv<number>({ v: 3 }, 3, 4), eqv<string>({}, "a", "a"));
console.log(twins({ a: 1, b: 1 }), twins({ a: "x", b: "y" }), twins<string | null>({ a: null, b: null }));
console.log(held({ v: 1 }, 1), held({ v: 1 }, 2), held({ v: null }, 2), held<number>({}, 2), held<number | null>({ v: null }, null), held<number | null>({ v: 4 }, null));
console.log(has({ items: [1, 2, 1] }, 1), has({ items: ["a"] }, "b"));
console.log(maybe(h, 1, 1), maybe(undefined, 1, 2), maybe(h, 1, 2));
// A comparison with an optional `T` on one side or both.
function given<T>(a: T | undefined, b: T): boolean { return a === b; }
function differ<T>(a: T | undefined, b: T | undefined): boolean { return a !== b; }
console.log(given(3, 3), given(undefined, 3), differ(undefined, undefined), differ(3, 4), differ("a", undefined));
