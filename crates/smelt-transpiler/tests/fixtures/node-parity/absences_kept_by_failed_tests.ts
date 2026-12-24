// A failed container test says nothing about an absent value, also where
// TypeScript does not know that one can be there.
const snl: Record<string, string | number | number[]> = { a: "x", b: 2, c: [1, 2] };
function f4(k: string): string { const v = snl[k]; if (Array.isArray(v)) return v.join("/"); return typeof v === "undefined" ? "u" : String(v); }
function f5(k: string): string { const v = snl[k]; if (Array.isArray(v)) return v.join("/"); return v === undefined ? "u" : String(v); }
function f6(k: string): string { const v = snl[k]; if (typeof v !== "object") return v === undefined ? "u" : String(v); return v.join("/"); }
const maps: Record<string, Map<string, number> | string> = { a: "x", m: new Map([["k", 1]]) };
function f7(k: string): string { const v = maps[k]; if (v instanceof Map) return String(v.size); return v === undefined ? "u" : v; }
function f8(k: string): unknown { const v = maps[k]; if (v instanceof Map) return v.size; return v; }
for (const k of ["a", "b", "c", "zz"]) { console.log(f4(k), f5(k), f6(k)); }
for (const k of ["a", "m", "zz"]) { console.log(f7(k), f8(k)); }

// The declared type has the `undefined`, and TypeScript drops it at the assignment.
function assigned(k: string): string {
  const v: string | number | number[] | undefined = snl[k];
  if (Array.isArray(v)) return v.join("/");
  return v === undefined ? "u" : String(v);
}
console.log(assigned("a"), assigned("c"), assigned("zz"));

// A parameter that may be absent, also reached by unchecked values.
function given(p?: string | number[] | null): string {
  if (Array.isArray(p)) return p.join("/");
  return p === null ? "null" : p === undefined ? "undefined" : "text " + p;
}
console.log(given([1, 2]), given("s"), given(JSON.parse("null") as any), given(undefined as any), given());

// An element past the end.
const rows: (string | string[])[] = ["a", ["b", "c"]];
function row(i: number): string {
  const [v] = rows.slice(i);
  if (Array.isArray(v)) return v.join("/");
  return v === undefined ? "u" : v;
}
console.log(row(0), row(1), row(5));

// Tests before it, in one condition, do rule the absent values out.
type Rule = string[] | { key: string } | string | null | undefined;
function both(c: Rule): string {
  if (c !== null && c !== undefined && !Array.isArray(c)) { return typeof c === "string" ? c.toUpperCase() : c.key; }
  return c === null ? "null" : c === undefined ? "undefined" : c.join("/");
}
function either(c: Rule): string {
  if (c == null || Array.isArray(c) || typeof c === "string") { return "other"; }
  return c.key;
}
for (const c of [["a", "b"], { key: "k" }, "s", null, undefined] as Rule[]) { console.log(both(c), either(c)); }

// A separator two tests leave a `RegExp` or a string.
type Separator = RegExp | number | string;
function parted(by: Separator | undefined, text: string): string[] {
  return typeof by === "number" || by === undefined ? text.split(",", by) : text.split(by);
}
function firstTwo(by: Separator | null, text: string): string[] {
  if (by !== null && typeof by !== "number") return text.split(by, 2);
  return [text];
}
console.log(parted(/[;,]/u, "a,b;c"), parted(";", "a,b;c"), parted(2, "a,b,c"), parted(undefined, "a,b"));
console.log(firstTwo(/[;,]/u, "a,b;c"), firstTwo(";", "a,b;c"), firstTwo(1, "a"), firstTwo(null, "a"));
