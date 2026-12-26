type P = string | number | number[];
function s(p: P | null | undefined): string { if (typeof p === "object") return String(p); return typeof p; }
function t(p: P | null): string { if (typeof p === "object") { if (p === null) return "null!"; p.push(1); return p.join(); } return `${p}`; }
function u(p: P | null | undefined): number { switch (typeof p) { case "object": return p?.length ?? -1; case "undefined": return -2; default: return 0; } }
function v(p: P | null | undefined): string { if (typeof p === "string" || p === null) return `<${p}>`; return typeof p; }
function w(p: P | undefined): P | undefined { if (typeof p !== "number") { const q = p; return q; } return p + 1; }
const l = [1, 2]; console.log(s(l), s(null), s("a"), s(undefined)); console.log(t(l), t(null), t("x"), l.length);
console.log(u(l), u(null), u(undefined), u("k")); console.log(v("q"), v(null), v(3), v(undefined)); console.log(w(l) === l, w(1), w(undefined), w("z"));
const x: any = null; console.log(s(x), u(x), v(x));
