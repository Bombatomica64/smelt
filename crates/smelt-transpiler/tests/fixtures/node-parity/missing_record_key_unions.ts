// A record read whose key may be missing, where the value is a union: a missing
// key is none of the arms.
const h: Record<string, string | string[]> = { a: "x", b: ["y", "z"] };
function t(label: string, run: () => unknown): void { try { console.log(label, run()); } catch (e) { console.log(label, "threw", e instanceof TypeError); } }
function kinds(k: string): string { const v = h[k]; let out = ""; if (typeof v === "string") { out += v.toUpperCase(); } else { for (const v2 of v) { out += v2; } } return out; }
function opt(v?: string | string[]): string { if (typeof v === "string") { return v; } else { return v === undefined ? "u" : v.join("+"); } }
function opt2(v?: string | string[] | number): string { if (typeof v === "string") return v; if (typeof v === "number") return "n"; return (v ?? ["d"]).join("+") + (v?.length ?? "-"); }
function nul(v: string | number | null): string { if (typeof v === "string") return v; return v === null ? "null" : v.toFixed(1); }
function len(k: string): number { return h[k].length; }
function valid(m: Record<string, unknown> | undefined, k: string): unknown { return m![k]; }
for (const k of ["a", "b", "zz"]) { t("kinds", () => kinds(k)); t("len", () => len(k)); t("u", () => valid({ a: 1 }, k)); }
console.log(opt("a"), opt(["b", "c"]), opt(), opt2("a"), opt2(["b", "c"]), opt2(), opt2(3), nul("a"), nul(2), nul(null));
const esc: Record<string, string> = { "&": "&amp;" };
console.log("a&b<".replace(/[&<]/g, (m) => esc[m]), "a&b<".replace(/[&<]/g, (m) => esc[m] || m));
function cb(f: (k: string) => unknown): unknown { return f("zz"); }
const nums: Record<string, number> = { a: 1 };
console.log(cb((k) => nums[k]), cb((k) => h[k]));
const sn: Record<string, string | number | null> = { a: "x", b: 2, c: null };
const snl: Record<string, string | number | number[]> = { a: "x", b: 2, c: [1, 2] };
function f1(k: string): string { const v = sn[k]; if (typeof v === "string") return v; return v === null ? "null" : v === undefined ? "undef" : v.toFixed(1); }
function f2(k: string): string { const v = snl[k]; if (typeof v === "string") return v.trim(); if (typeof v === "number") return v.toFixed(1); return String(v.length); }
function f3(k: string): string { const v = snl[k]; if (v === undefined) return "u"; if (typeof v !== "string" && typeof v !== "number") { v.push(3); return v.join("-"); } return String(v); }
function f4(k: string): string { const v = snl[k]; if (Array.isArray(v)) return v.join("/"); return typeof v === "undefined" ? "u" : String(v); }
for (const k of ["a", "b", "c", "zz"]) { t("f1", () => f1(k)); t("f2", () => f2(k)); t("f3", () => f3(k)); t("f4", () => f4(k)); }
// The truth of a union's arms
type U = string | number | boolean | string[] | { a: number } | null;
const v: U[] = ["", "x", 0, 2, NaN, true, false, [], { a: 1 }, null];
function q(u?: U): string { return u ? "T" : "F"; }
function w(u: string | string[]): string { return u ? "T" : "F"; }
function o(u: string | number | undefined): number { return u ? 1 : 0; }
console.log(v.map((x) => q(x)).join(""), q(), w(""), w("a"), w([]), o(0), o(""), o("a"), o(undefined));
const r: Record<string, string | string[]> = { a: "", b: "x", c: [] };
for (const k of ["a", "b", "c", "zz"]) { console.log(k, r[k] ? "T" : "F", !r[k], r[k] || "d"); const p = r[k]; if (p) console.log(p.length); }
console.log(["", "b"].filter((x) => x || 0).length, v.filter((x) => x).length);
