// truthiness of every type
function t(b: boolean): string { return b ? "T" : "F"; }
function* gen(): Generator<number> { yield 1; }
function union(n: number): string | number | boolean { return n === 0 ? "" : n === 1 ? 0 : n === 2 ? true : NaN; }
function objects(n: number): number[] | { a: number } { return n === 0 ? [] : { a: 1 }; }
function mixed(n: number): number[] | string { return n === 0 ? [] : n === 1 ? "" : "x"; }
function maybeMixed(n: number): number[] | string | undefined { return n === 3 ? undefined : mixed(n); }
function withGen(n: number): Generator<number> | string { return n === 0 ? gen() : ""; }
function maybeSym(n: number): symbol | undefined { return n === 0 ? undefined : Symbol("s"); }
function maybeZero(n: number): number | null | undefined { return n === 0 ? null : n === 1 ? undefined : n === 2 ? 0 : n; }
function same<T>(x: T): string { if (x) return "T"; return "F"; }
function sameOpt<T>(x: T | undefined): string { if (x) return "T"; return "F"; }
for (const n of [0, 1, 2, 3]) {
  const u = union(n), o = objects(n), m = mixed(n), mm = maybeMixed(n), g = withGen(n), s = maybeSym(n), z = maybeZero(n);
  console.log(t(!!u), t(!!o), t(!!m), t(!!mm), t(!!g), t(!!s), t(!!z), u ? 1 : 0, mm ? 1 : 0, z ? 1 : 0);
}
const o: { [k: string]: number } = { a: 1, "": 2 };
for (const k in o) { if (k) console.log("key", k); else console.log("empty key"); }
function keyed<K extends keyof { a: 1; b: 2 }>(k: K): string { return k ? "K" : "-"; }
function anyKey(k: PropertyKey): string { return k ? "K" : "-"; }
console.log(keyed("a"), anyKey(""), anyKey("a"), anyKey(0), anyKey(3), anyKey(Symbol("q")));
console.log(same(0), same("a"), same([]), same(null), sameOpt(0), sameOpt(undefined), sameOpt("q"));
console.log([0, 1, NaN].filter((x) => x), ["", "a"].filter((x) => x), [0, 1, 2, 3].map(union).filter((x) => x));
console.log([0, 1, 2, 3].filter((n) => maybeMixed(n)), [0n, 1n].filter((n) => n));
let calls = 0;
const next = (): number[] => { calls += 1; return []; };
console.log([1, 2].every(() => next()), calls);
const ro: Readonly<{ a: number }> = { a: 0 };
console.log(ro ? 1 : 0, NaN ? 1 : 2);
function called(): void {}
function sym(): symbol { return Symbol("s"); }
console.log(Boolean(called), Boolean(sym()), sym() ? 1 : 2, Boolean([1].map), Boolean(new Set()), Boolean({ a: 1 }));
function zeroIsFalsy(n: number): number | undefined { return n === 9 ? undefined : n; }
function count(n: number): number { return n; }
function listOf(n: number): number[] { return [n]; }
function size(n: number): bigint { return BigInt(n); }
console.log([0, 1, 9].filter(zeroIsFalsy), [0, 1, 2, 3].filter(union), [0, 2].filter(count), [0, 1].filter(listOf), [0, 1].some(count), [0, 1].filter(size));
