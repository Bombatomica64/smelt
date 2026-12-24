// `if (r.ok)` tells the arms of a union apart when `ok` is a literal in each of them.
function a<T>(x: T | undefined, d: T): T { return x !== undefined ? x : d; }
function b<T>(o: { v?: T }): T { return o.v!; }
type S = { ok: true; value: string } | { ok: false; value: undefined };
function c(s: S, d: string): string { return s.ok ? s.value : d; }
function e(s: S, d: string): string { if (s.ok) { return s.value.toUpperCase(); } return d; }
console.log(a("x", "y"), a(undefined, 3), b({ v: 4 }), c({ ok: true, value: "s" }, "d"), c({ ok: false, value: undefined }, "d"), e({ ok: true, value: "s" }, "d"));
type R<T> = { ok: true; value: T } | { ok: false; error: string };
function unwrap<T>(r: R<T>, d: T): T { if (!r.ok) { console.log(r.error); return d; } return r.value; }
function orElse<T>(r: R<T>, d: T): T { return !r.ok ? d : r.value; }
function both<T>(r: R<T>, q: R<T>, d: T): T { return r.ok && q.ok ? q.value : d; }
function either(r: R<number>): string { return r.ok ? "n" + (r.value + 1) : r.error.toUpperCase(); }
const good: R<number> = { ok: true, value: 4 }, bad: R<number> = { ok: false, error: "no" };
console.log(unwrap(good, 0), unwrap(bad, 7), orElse(good, 1), orElse(bad, 1), both(good, good, 2), both(good, bad, 2), either(good), either(bad));
type Z = { n: 0; a: string } | { n: 1 | 2; b: number };
function zero(z: Z): string { return z.n ? "b" + (z.b + 1) : "a" + z.a.length; }
console.log(zero({ n: 0, a: "xy" }), zero({ n: 2, b: 5 }));
type Opt = { flag?: true; x: string } | { flag: false; y: number };
function opt(o: Opt): string { return o.flag ? o.x : "other"; }
console.log(opt({ flag: true, x: "x" }), opt({ x: "gone" }), opt({ flag: false, y: 1 }));
function loop(items: R<string>[]): string { let out = ""; for (const r of items) { if (!r.ok) continue; out += r.value.toUpperCase(); } return out; }
console.log(loop([{ ok: true, value: "a" }, { ok: false, error: "e" }, { ok: true, value: "b" }]));
