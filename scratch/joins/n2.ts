interface Rec { column: number; }
const cursor: Rec = { column: 4 };
function a(w: Rec | undefined, up: boolean) { return w ?? (up ? cursor : 7); }
function b(w: Rec | null, up: boolean) { return w ?? (up ? "s" : 7); }
function c(w: Rec | undefined, up: boolean): Rec | number { return w ?? (up ? cursor : 7); }
function d(w: number | undefined, up: boolean) { return w ?? (up ? cursor : "x"); }
function e(w: Rec | undefined, v: Rec | number | undefined) { return w ?? v; }
function f(w: Rec | undefined, up: boolean) { return w ?? (up ? cursor : null); }
function g(w: string[] | undefined, up: boolean) { return w ?? (up ? [1] : "none"); }
function h(w: Rec | number | undefined, up: boolean) { return w ?? (up ? cursor : "z"); }
function i(w: Rec | undefined, u: Rec | number) { return w ?? u; }
function j(w: Rec | undefined, u: Rec | number) { return w || u; }
const show = (v: unknown): string => JSON.stringify(v) ?? "undefined";
console.log(show(a({ column: 1 }, true)), show(a(undefined, true)), show(a(undefined, false)));
console.log(show(b({ column: 1 }, true)), show(b(null, true)), show(b(null, false)));
console.log(show(c({ column: 1 }, true)), show(c(undefined, true)), show(c(undefined, false)));
console.log(show(d(0, true)), show(d(undefined, true)), show(d(undefined, false)));
console.log(show(e(cursor, 2)), show(e(undefined, 2)), show(e(undefined, undefined)));
console.log(show(f(undefined, true)), show(f(undefined, false)));
console.log(show(g(["q"], true)), show(g(undefined, true)), show(g(undefined, false)));
console.log(show(h(3, true)), show(h(undefined, true)), show(h(undefined, false)));
console.log(show(i(undefined, 5)), show(i(cursor, 5)), show(j(undefined, 6)), show(j(cursor, 6)));
