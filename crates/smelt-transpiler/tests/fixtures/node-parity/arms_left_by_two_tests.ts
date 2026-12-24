// Two tests of one local leave the arms both leave.
type Rule = string[] | { key: string } | string | null | undefined;
function either(c: Rule): string {
  if (c == null || Array.isArray(c) || typeof c === "string") { return "other"; }
  return c.key;
}
interface K { key: string }
type Named = string[] | K | string | null | undefined;
function named(c: Named): string {
  if (c == null || Array.isArray(c) || typeof c === "string") { return "other"; }
  return c.key;
}
function two(c: string[] | K | null | undefined): string {
  if (c == null || Array.isArray(c)) { return "other"; }
  return c.key;
}
console.log(either({ key: "k" }), named({ key: "k" }), two({ key: "k" }));
class Dot { at = 1; }
type Mixed = Dot | K | number | string[] | null;
function and(m: Mixed): string {
  if (m !== null && typeof m !== "number" && !Array.isArray(m) && !(m instanceof Dot)) { return m.key.toUpperCase(); }
  return m instanceof Dot ? "dot " + m.at : String(m);
}
console.log(and({ key: "q" }), and(new Dot()), and(4), and(["a"]), and(null));
// A predicate's own type rules out no arm.
interface Shape { kind: string; size?: number }
const big = (s: Shape | number | string): s is { kind: string; size: number } => typeof s === "object" && s.size !== undefined;
function area(s: Shape | number | string): string {
  if (big(s) && typeof s === "object") { return s.kind + s.size; }
  return "small";
}
console.log(area({ kind: "k", size: 2 }), area(3), area({ kind: "z" }));
