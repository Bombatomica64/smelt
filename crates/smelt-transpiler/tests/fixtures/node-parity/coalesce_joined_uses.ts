// `value ?? fallback` over two kinds of value, read, returned, passed, stored and awaited.
interface A { kind: string }
interface B { name?: string; n?: number; list?: number[] }
type S = A | string;
function text(p: B | undefined, q: A | null | undefined): string { const r = p?.name ?? q; return r === null ? "null" : r === undefined ? "undefined" : typeof r === "string" ? r : r.kind; }
function strict(p: B | undefined, q: number | null | undefined): boolean[] { const r = p?.name ?? q; return [r === null, r === undefined, typeof r === "number"]; }
function show(p: B | undefined, q: string | null | undefined): string { return `${p?.n ?? q}`; }
function passed(p: B | undefined, q: S | null): string { return take(p?.name ?? q); }
function take(s: S | null): string { return s === null ? "none" : typeof s === "string" ? s : s.kind; }
function hinted(p: B | undefined, q: A): string { const r: S = p?.name ?? q; return typeof r === "string" ? r : r.kind; }
function lists(p: B | undefined, q: string | null): string { const r = p?.list ?? q; return Array.isArray(r) ? "list " + r.length : "text " + r; }
function returned(p: B | undefined, q: A | null): string | A | null { return p?.name ?? q; }
function nested(p: B | undefined, q: B | undefined, z: boolean): string { return String(p?.name ?? q?.n ?? z); }
function element(xs: string[], i: number, q: number | null): string { return String(xs[i] ?? q); }
function assigned(o: { v?: string | number }, p: B): string | number | undefined { o.v = p.name ?? p.n; return o.v; }
class C { b: B | null; constructor(b: B | null) { this.b = b; } get(q: A): S { return this.b?.name ?? q; } }
async function later(p: B | undefined, f: () => Promise<number>): Promise<string> { const r = p?.name ?? (await f()); return typeof r + r; }
const a: A = { kind: "ka" }; const b: B = { name: "nb", n: 2, list: [1, 2] }; const e: B = {};
console.log(text(b, a), text(e, a), text(e, null), text(undefined, undefined));
console.log(strict(b, 1), strict(e, 1), strict(e, null), strict(undefined, undefined));
console.log(show(b, "q"), show(e, "q"), show(e, null), show(e, undefined));
console.log(passed(b, null), passed(e, a), passed(e, null), passed(undefined, "s"));
console.log(hinted(b, a), hinted(e, a), lists(b, null), lists(e, null), lists(e, "t"));
console.log(returned(b, null), returned(e, a), returned(e, null), returned(e, a) === a);
console.log(nested(b, b, true), nested(e, b, true), nested(e, e, true), element(["x"], 0, 1), element(["x"], 3, 1), element([], 0, null));
console.log(assigned({}, b), assigned({}, { n: 4 }), assigned({}, e), new C(b).get(a), new C(null).get(a) === a);
let ran = 0;
later(b, async () => { ran += 1; return 5; }).then((x) => { console.log(x, ran); return later(e, async () => { ran += 1; return 5; }); }).then((x) => console.log(x, ran));
