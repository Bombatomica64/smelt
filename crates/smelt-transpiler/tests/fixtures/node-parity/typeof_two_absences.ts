// `typeof` of a typed value that may be `null`, `undefined` or both.
function both(x?: string | null): string {
  let out = "";
  if (typeof x === "object") out += "object,";
  if (typeof x !== "object") out += "not object,";
  if (typeof x === "undefined") out += "undefined,";
  if (typeof x === "string") out += "string,";
  return out;
}
function nul(x: number | null): string { return typeof x === "object" ? "object" : typeof x === "number" ? "number" : "other"; }
function rec(x?: { a: number } | null): string { return (typeof x === "object") + "," + (typeof x === "undefined"); }
class Holder { v: string | null | undefined = null; kind(): string { if (typeof this.v === "object") return "object"; return "no"; } }
console.log(both(), both(null), both("s"), nul(null), nul(1), rec(), rec(null), rec({ a: 1 }), new Holder().kind());
