type Key = string | number | symbol;
function index(v: Key | null | undefined, n = 10): string {
  switch (typeof v) {
    case "number": return Number.isInteger(v) && v >= 0 && v < n ? "index" : "number";
    case "symbol": return "symbol";
    case "string": return /^\d+$/.test(v) ? "digits" : v + "!";
    case "undefined": return "undefined";
    default: return v === null ? "null" : "other";
  }
}
console.log(index(3), index(30), index("12"), index("a"), index(Symbol("s")), index(null), index(undefined));
function single(v: string | number | null): number {
  switch (typeof v) { case "number": return v + 1; case "string": return v.length; default: return -1; }
}
console.log(single(1), single("abc"), single(null));
function one(v: number | undefined): number { switch (typeof v) { case "number": return v * 2; default: return 0; } }
console.log(one(2), one(undefined));
function list(v: Key | number[] | null | undefined): string {
  switch (typeof v) { case "string": case "number": return `k${v}`; case "object": return Array.isArray(v) ? `l${v.length}` : "null"; default: return typeof v; }
}
console.log(list("a"), list(1), list([1, 2]), list(null), list(undefined), list(Symbol("q")));
function kind(v: Key | null | undefined): string { const t = typeof v; return t === "number" ? "n" : t; }
console.log(kind(1), kind(null), kind(undefined), kind("s"));
