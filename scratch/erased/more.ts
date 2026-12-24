interface P { x: number; } interface Q { x: number; tag: string; }
const p: P = { x: 1 }; const q: Q = { x: 2, tag: "q" };
function a(w: P | undefined, up: boolean) { return w ?? (up ? q : "none"); }
function b(w: P | undefined, up: boolean) { const r = w ?? (up ? q : 0); return typeof r === "number" ? r : r.x; }
function c(w: P[] | undefined, up: boolean) { return w ?? (up ? [q] : []); }
function d(w: string | null, n: number) { return w ?? [n]; }
function e(w: number[] | undefined, n: string) { const r = w ?? [n, "k"]; return r.map((v) => typeof v).join(); }
function f(w: boolean | undefined, up: number) { return w ?? (up > 1 ? "big" : up > 0 ? up : null); }
function g(w: P | null, up: boolean) { return w || (up ? 3 : "t"); }
function h(w: (() => number) | undefined, up: boolean) { return w ?? (up ? () => 5 : 6); }
function i(w: { a: number } | undefined, up: boolean) { return w ?? (up ? { a: 1, b: 2 } : { a: 3 }); }
console.log(a(p, true), a(undefined, true), a(undefined, false));
console.log(b(p, true), b(undefined, true), b(undefined, false), c(undefined, true), c(undefined, false), c([p], true));
console.log(d("s", 1), d(null, 1), e(undefined, "z"), e([1], "z"), f(false, 1), f(undefined, 2), f(undefined, 1), f(undefined, 0));
console.log(g(p, true), g(null, true), g(null, false), i(undefined, true), i(undefined, false), i({ a: 9 }, true));
const k = h(undefined, true); console.log(typeof k === "function" ? k() : k, h(undefined, false));
