// Tests for `null` and `undefined`, loose and strict, of a value whose type is a union
// with `object` in it.
type U = Record<string, number> | object | null | undefined;
type V = Record<string, number> | object | null;
type W = Record<string, number> | object | undefined;
type X = Record<string, number> | string | object | null | undefined;
type G<T> = Record<string, T> | Record<number, T> | object | null | undefined;
function u(o: U): string {
  const r: string[] = [];
  if (o == null) r.push("==null"); if (o != null) r.push("!=null");
  if (null == o) r.push("null=="); if (undefined != o) r.push("undef!=");
  if (o == undefined) r.push("==undef"); if (o != undefined) r.push("!=undef");
  if (o === null) r.push("===null"); if (o !== null) r.push("!==null");
  if (o === undefined) r.push("===undef"); if (o !== undefined) r.push("!==undef");
  if (!o) r.push("!o"); if (o) r.push("o"); r.push(o ? "t" : "f");
  r.push(typeof o); if (typeof o === "undefined") r.push("tundef"); if (typeof o === "object") r.push("tobj");
  if (typeof o !== "undefined") r.push("tdef");
  r.push((o ?? "dflt") === "dflt" ? "dflt" : "own");
  r.push(String(o?.toString === undefined)); r.push(String(o && "k" in o)); r.push(String(o || "or"));
  return r.join(" ");
}
function v(o: V): string {
  return [o == null, o === null, o != null, !o, typeof o, (o ?? 1) === 1, o == undefined].join(" ");
}
function w(o: W): string {
  return [o == null, o === undefined, o != null, !o, typeof o, (o ?? 1) === 1, o === void 0].join(" ");
}
function x(o: X): string {
  if (o == null) return "none"; if (o === "") return "empty";
  return [typeof o, !o, o === undefined].join(" ");
}
function g<T>(o: G<T>): string {
  if (o === undefined) return "undef"; if (o === null) return "null"; return "some " + Object.keys(o).length;
}
function g2<T>(o: G<T>): string { if (o == null) return "none"; return "some"; }
function two(a: U, b: U): string { return [a == b, a === b, a != b, a !== b].join(" "); }
let kept: U = undefined;
function late(): string { if (kept == null) return "none"; return "some"; }
class C { o: U = undefined; t(): string { if (this.o == null) return "none"; if (this.o === undefined) return "u"; return "some"; } }
function sw(o: U): string { switch (o) { case null: return "null"; case undefined: return "undef"; default: return "some"; } }
const d = { k: 1 };
for (const o of [undefined, null, {}, d] as U[]) { console.log("u", u(o)); console.log("g", g(o), g2(o)); console.log("sw", sw(o)); }
for (const o of [null, d] as V[]) console.log("v", v(o));
for (const o of [undefined, d] as W[]) console.log("w", w(o));
for (const o of [undefined, null, "", "a", d] as X[]) console.log("x", x(o));
console.log(two(undefined, null), "|", two(null, null), "|", two(undefined, undefined), "|", two(d, d), "|", two(d, null), "|", two({}, {}));
console.log(late()); kept = null; console.log(late()); kept = d; console.log(late());
const c = new C(); console.log(c.t()); c.o = null; console.log(c.t()); c.o = d; console.log(c.t());
export {};
