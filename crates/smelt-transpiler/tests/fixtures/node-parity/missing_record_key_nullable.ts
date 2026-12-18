// A record read whose key may be missing, where the value itself may be `null`
// or `undefined`: a missing key is not `null`.
interface P { n: number }
const r: Record<string, P | null> = { a: { n: 1 }, b: null };
const s: Record<string, string | null> = { a: "x", b: null, e: "" };
const f: Record<string, number | null> = { a: 0, b: null };
const o: Record<string, string | undefined> = { a: "x", b: undefined };
function t(label: string, run: () => unknown): void { try { console.log(label, run()); } catch (e) { console.log(label, "threw", e instanceof TypeError); } }
for (const k of ["a", "b", "e", "zz"]) {
  t("P", () => { const p = r[k]; return [String(p), `${p}`, typeof p, typeof p === "undefined", typeof p === "object", p === undefined, p !== null, p == null, !p].map((x) => String(x)).join("|"); });
  t("S", () => { const p = s[k]; return [String(p), `${p}`, typeof p, typeof p === "undefined", typeof p === "string", p === undefined, p !== null, p == null, !p, p ?? "d", p || "d"].map((x) => String(x)).join("|"); });
  t("F", () => { const p = f[k]; return [String(p), `${p}`, typeof p, typeof p === "undefined", typeof p === "number", p === undefined, p !== null, p == null, !p, p ?? 9, p || 9].map((x) => String(x)).join("|"); });
  t("O", () => { const p = o[k]; return [String(p), `${p}`, typeof p, typeof p === "undefined", p === undefined, p !== undefined, p == null, !p, p ?? "d", k in o].map((x) => String(x)).join("|"); });
  t("dir", () => [String(r[k] === undefined), String(r[k] === null), String(s[k] === undefined), typeof f[k], String(s[k])].join("|"));
  t("n", () => { const p = r[k]; return p!.n; });
  t("g", () => { const p = r[k]; if (p === undefined) return "u"; if (p === null) return "n"; return p.n; });
  t("c", () => { const p = r[k]; return p?.n ?? "d"; });
  t("orN", () => { const p = r[k] || r["a"]; return p === undefined ? "u" : p === null ? "n" : p.n; });
  t("ncN", () => { const p = r[k] ?? r["zz"]; return p === undefined ? "u" : p === null ? "n" : p.n; });
  console.log("log", r[k], s[k], f[k], o[k]);
}
function pass(p: P | null | undefined): string { return p === undefined ? "u" : p === null ? "n" : "p"; }
console.log(pass(r["a"]), pass(r["b"]), pass(r["zz"]));
r["c"] = r["b"]; r["d"] = r["a"]; console.log(r["c"] === null, r["d"]?.n, Object.keys(r).length);
const { a, b, zz } = r; console.log(a?.n, b === null, zz === undefined);
function ann(k: string): string { const p: P | null = r[k]; return p === undefined ? "u" : p === null ? "n" : String(p.n); }
console.log(ann("a"), ann("b"), ann("zz"));
function slot(p: P | null): string { return p ? "p" : "none"; }
console.log(slot(r["a"]), slot(r["b"]), slot(r["zz"]));
function ret(k: string): P | null { return r[k]; }
console.log(ret("a")?.n, ret("b") === null, ret("zz") == null);
class Box<T> { items: Record<string, T> = {}; get(k: string): T { return this.items[k]; } has(k: string): boolean { return this.items[k] !== undefined; } }
const box = new Box<number>(); box.items["a"] = 1; console.log(box.get("a"), box.has("a"), box.has("zz"));
function loose(k: string): string { const p = r[k]; return [p == null, p != null, p == undefined, r[k] == null].join(); }
for (const k of ["a", "b", "zz"]) console.log(k, loose(k));
function declared(p: P | null): boolean { return p == undefined; }
function param(p: P | null | undefined): string { return [p == null, p == undefined, p === null, p === undefined].join(); }
console.log(declared(null), declared({ n: 1 }), param(null), param(undefined), param({ n: 1 }));
