// A value of a union with an absent arm, over a type parameter, read where the absence is ruled out.
interface Box<T> { v: T; w?: T }
type Src<T> = T[] | string | undefined;
type Rec<T> = Box<T> | string | undefined;
type Fn<T> = ((x: T) => T) | string | undefined;
type Nul<T> = T[] | string | null;
function spread<T>(s: Src<T>, o: T): string { return s === undefined || typeof s === "string" ? "-" : [...s, o].join(); }
function spreadIn<T>(s: Src<T>): string { if (!Array.isArray(s)) return "-"; return String(Math.max(...(s.map(Number)))); }
function element<T>(s: Src<T>): string { return Array.isArray(s) ? String(s[0]) + s.length : "-"; }
function first<T>(s: Src<T>): string { if (s === undefined || typeof s === "string") return "-"; const [a, ...b] = s; return String(a) + "|" + b.join(); }
function given<T>(s: Src<T>): T[] { return s === undefined || typeof s === "string" ? [] : s; }
function passed<T>(s: Src<T>): string { return s === undefined || typeof s === "string" ? "-" : JSON.stringify(s) + given<T>(s).length; }
function captured<T>(s: Src<T>): () => string { if (s === undefined || typeof s === "string") return () => "-"; return () => s.map((x) => String(x)).join("+"); }
function walked<T>(s: Src<T>): string { let r = ""; if (Array.isArray(s)) for (const x of s) r += String(x); else if (s) for (const c of s) r += c + "."; return r; }
function kept<T>(s: Src<T>): T[] { if (s === undefined || typeof s === "string") return []; const k = s; k.push(k[0]); return k; }
function text<T>(s: Src<T>): string { return typeof s === "string" ? `${s}!` + s.length + s.toUpperCase() + s[0] : "-"; }
function field<T>(s: Rec<T>): string { return s === undefined || typeof s === "string" ? "-" : String(s.v) + String(s.w); }
function fields<T>(s: Rec<T>): string { if (s === undefined || typeof s === "string") return "-"; const { v, w } = s; return String(v) + String(w) + Object.keys(s).join(); }
function copied<T>(s: Rec<T>, o: T): string { return s === undefined || typeof s === "string" ? "-" : JSON.stringify({ ...s, w: o }); }
function written<T>(s: Rec<T>, o: T): string { if (s === undefined || typeof s === "string") return "-"; s.v = o; return JSON.stringify(s); }
function called<T>(s: Fn<T>, o: T): string { return typeof s === "function" ? String(s(o)) : "-"; }
function mapped<T>(s: Fn<T>, o: T[]): string { return typeof s === "function" ? o.map(s).join() : "-"; }
function nulled<T>(s: Nul<T>, o: T): string { return s === null || typeof s === "string" ? "-" : [...s, o].join() + s.length; }
function chosen<T>(s: Src<T>, d: T[]): string { return (typeof s === "string" ? d : s ?? d).join(); }
function truthy<T>(s: Src<T>): string { return s && typeof s !== "string" ? s.concat(s).join() : "-"; }
function switched<T>(s: Src<T>): string { switch (typeof s) { case "string": return "s" + s; case "undefined": return "u"; default: return "l" + s.length; } }
function set<T>(s: Src<T>): number { return s === undefined || typeof s === "string" ? 0 : new Set(s).size; }
const at = <X>(xs: X[], i: number): X | undefined => xs[i];
for (const i of [0, 1]) {
  const s = at([[3, 4]], i), t = at(["ab"], i), r = at([{ v: 1 } as Box<number>], i), f = at([(x: number) => x + 1], i);
  console.log(spread(s, 5), spread(t, 5), spreadIn(s), element(s), element(t), first(s), given(s).length, passed(s), captured(s)(), captured(t)());
  console.log(walked(s), walked(t), kept(s).join(), s?.length, text(s), text(t), field(r), fields(r), copied(r, 9), written(r, 8), r?.v);
  console.log(called(f, 1), mapped(f, [1, 2]), nulled(s ?? null, 7), chosen(s, [0]), chosen(t, [0]), truthy(s), truthy(t), switched(s), switched(t), set(s));
}
