type Key = string | number | symbol;
function a(v: Key | null | undefined): boolean { if (typeof v === "number") return Number.isInteger(v) && v >= 0; return false; }
function b(v: string | number | null): boolean { if (typeof v === "number") return Number.isInteger(v) && v >= 0; return false; }
function c(v: string | boolean | undefined): string { if (typeof v === "string") return /^\d+$/.test(v) ? "digits" : `<${v}>`; return typeof v; }
function d(v: Key | boolean | null | undefined): string { if (typeof v === "string" || typeof v === "number") return `k${v}`; return String(v); }
function e(v: string | number | null | undefined): string { if (v == null) return "none"; if (typeof v === "string") return v.trim() + v.length; return v.toFixed(1); }
function f(v: number[] | string | null | undefined): number { if (typeof v === "object" && v !== null) { v.push(9); return v.length; } return typeof v === "string" ? v.length : -1; }
console.log(a(1), a(-1), a("x"), a(null), a(undefined));
console.log(b(1), b(1.5), b("x"), b(null));
console.log(c("12"), c("ab"), c(true), c(undefined));
console.log(d("q"), d(4), d(false), d(null), d(undefined));
console.log(e(null), e(" ab "), e(2));
const xs = [1, 2]; console.log(f(xs), xs.length, f("abc"), f(null));
