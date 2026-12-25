// An object the checker did not check against its type can lack a required key.
interface R { a: number | undefined; b?: string }
interface S { a?: number }
type P = { b?: string };
const e = {} as R; console.log(e, Object.keys(e), "a" in e);
const j = JSON.parse("{}") as R; console.log(j, Object.keys(j));
const j2 = JSON.parse('{"a":null}') as { a: number | null | undefined }; console.log(j2);
const s: S = {}; const f = s as R; console.log(f, Object.keys(f));
const p: P = {}; const q = p as R; console.log(q, Object.keys(q));
const sp = { ...e }; console.log(sp, Object.keys(sp));
const sq: R = { ...e, b: "x" }; console.log(sq, Object.keys(sq));
const w = {} as R; w.a = undefined; console.log(w, Object.keys(w));
const full: R = { a: undefined }; console.log(full, Object.keys(full));
function mk(n: number): R { const r = {} as R; if (n) r.a = n; return r; } console.log(mk(0), mk(1));
const pt: Partial<R> = {}; console.log(pt, Object.keys(pt));
const rq: Required<S> = { a: 1 }; console.log(rq);
const jn = [1].length < 2 ? { x: 1 } : { x: 1, y: 2 }; console.log(jn, Object.keys(jn), "y" in jn);
const li = [{ x: 1 }, { x: 1, y: 2 }]; console.log(li, li.map((v) => Object.keys(v).length));
function parse<T>(text: string): T { return JSON.parse(text) as T; }
const g1 = parse<R>("{}"); console.log(g1, Object.keys(g1), "a" in g1);
const many = JSON.parse('[{},{"a":1}]') as R[]; console.log(many, many.map((v) => "a" in v));
interface Outer { inner: { deep: string | undefined }; list: { d: number | undefined }[] }
const nested = JSON.parse('{"inner":{},"list":[{},{"d":2}]}') as Outer; console.log(nested, Object.keys(nested.inner), nested.list.map((v) => Object.keys(v).length));
interface G { tag: string | undefined; n: number }
function isG(v: unknown): v is G { return typeof v === "object" && v !== null && "n" in v; }
const un: unknown = { n: 1 }; if (isG(un)) console.log(un, Object.keys(un), "tag" in un);
interface D { gone: number | undefined; kept: number | undefined }
const d: D = { gone: 1, kept: undefined }; console.log(d, "gone" in d); delete d.gone; console.log(d, "gone" in d, Object.keys(d));
interface W { a: number | undefined }
const seen: W = e; console.log("a" in seen, Object.keys(seen), "a" in (full as W));
interface Clean { c: number | undefined }
const clean: Clean = { c: undefined }; console.log(clean, Object.keys(clean), "c" in clean, { ...clean });
const dict: Record<string, number | undefined> = { ...clean }; console.log(dict, Object.keys(dict));
interface Left { cut: number | undefined; own: number | undefined }
interface Right { cut: number | undefined }
const left: Left = { cut: 1, own: undefined }; const right: Right = left; delete right.cut;
console.log(left, "cut" in left, Object.keys(left), "cut" in right);
interface Held<T> { value: T; maybe: T | undefined }
const held = JSON.parse('{"value":1}') as Held<number | undefined>; console.log(held.value, "value" in held, "maybe" in held, Object.keys(held));
interface Leaf { deep: number | undefined; near: number }
interface Deep { a: { b: { c: { d: { e: Leaf } } } } }
interface Bare { a: { b: { c: { d: { e: { near: number } } } } } }
const bare: Bare = { a: { b: { c: { d: { e: { near: 1 } } } } } };
const five = (bare as Deep).a.b.c.d.e; console.log(five, "deep" in five, Object.keys(five));
interface Eaf { deep: number | undefined }
interface Seen { a: { b: { c: { d: { e: Eaf } } } } }
const again: Seen = JSON.parse('{"a":{"b":{"c":{"d":{"e":{"near":2}}}}}}') as Deep;
const eaf = again.a.b.c.d.e; console.log("deep" in eaf, Object.keys(eaf).includes("deep"));
