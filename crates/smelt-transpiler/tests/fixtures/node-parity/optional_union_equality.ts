// `===` on unions that may be absent, and `includes` on a list whose elements may be.
interface Box { v: number }
type U = Box | string;
type S = number | string;
function same(a: U | undefined, b: U | undefined): boolean { return a === b; }
function half(a: U | undefined, b: U): boolean { return a === b; }
function both(a: U, b: U): boolean { return a === b; }
function scal(a: S | undefined, b: S | undefined): boolean { return a === b; }
function shalf(a: S | null, b: S): boolean { return a !== b; }
function plain(a: S, b: S): boolean { return a === b; }
function one(a: S | undefined, b: number): boolean { return a === b; }
function gen<T>(a: T | undefined, b: T | undefined): boolean { return a === b; }
function unk(a: unknown, b: S | undefined): boolean { return a === b; }
function apart(a: S | undefined, b: S | null): boolean { return a === b; }
function loose(a: S | undefined, b: S | null): boolean { return a == b; }
const x: Box = { v: 1 }, y: Box = { v: 1 };
console.log(same(x, y), same(x, x), same("a", "a"), same(undefined, undefined), same(x, undefined));
console.log(half(x, y), half(x, x), half("a", "a"), half(undefined, "a"));
console.log(both(x, y), both(x, x), both("a", "a"));
console.log(scal(NaN, NaN), scal(1, 1), scal("1", 1), scal(undefined, undefined), scal(undefined, "a"));
console.log(shalf(NaN, NaN), shalf(1, 1), shalf(null, 1));
console.log(plain(NaN, NaN), plain(1, 1), plain("1", 1), one(NaN, NaN), one(1, 1), one("1", 1));
console.log(gen(NaN, NaN), gen(x, y), gen(x, x), gen(undefined, undefined), unk(NaN, NaN), unk(undefined, undefined), unk(1, 1));
console.log(apart(undefined, null), apart(1, 1), apart(NaN, NaN), loose(undefined, null), loose(1, "1"), loose(NaN, NaN));
const ns: (number | undefined)[] = [NaN, 1, undefined];
const us: (S | undefined)[] = [NaN, "a", undefined];
const bs: (Box | undefined)[] = [x, undefined];
const ms: (number | null)[] = [NaN, null];
const m: number | undefined = Math.random() < 2 ? NaN : undefined;
console.log(ns.includes(NaN), ns.includes(1), ns.includes(2), ns.includes(undefined), ns.includes(m));
console.log(us.includes(NaN), us.includes("a"), us.includes(1), us.includes(undefined));
console.log(bs.includes(x), bs.includes(y), bs.includes(undefined), ms.includes(NaN), ms.includes(null), ms.includes(3));
console.log(ns.indexOf(1), us.indexOf("a"), bs.indexOf(x), ms.indexOf(null), us.lastIndexOf("a"));
export {};
