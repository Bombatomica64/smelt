// A union that may be absent: a `typeof` test removes the arms and the absence
// it names, and a ternary over an optional object keeps the object.
export {};
interface Part { name: string; size?: number }

function byKind(u: Part | string | null): string {
  return typeof u === "string" ? u : u === null ? "null" : u.name;
}
function byExit(u: Part | string | undefined): string {
  if (typeof u === "string") return u;
  if (!u) return "none";
  return u.name;
}
function bothAbsences(u: Part | string | number | null | undefined): string {
  if (typeof u !== "string") {
    if (u == null) return String(u);
    return typeof u === "number" ? "n" + u : u.name;
  }
  return u;
}
function notObject(u: Part | string | null): string {
  return typeof u !== "object" ? u : u === null ? "nul" : u.name;
}
function eachKind(u: Part | string | null | undefined): string {
  if (typeof u === "undefined") return "U";
  if (typeof u === "object") return u === null ? "N" : u.name;
  return u;
}
function list(u: number[] | string | undefined): number {
  return typeof u === "string" ? u.length : u === undefined ? -1 : u.length * 10;
}
console.log(byKind(null), byKind("s"), byKind({ name: "x" }), byExit(undefined), byExit("t"), byExit({ name: "y" }));
console.log(bothAbsences(null), bothAbsences(undefined), bothAbsences(3), bothAbsences("s"), bothAbsences({ name: "D" }));
console.log(notObject(null), notObject("e"), notObject({ name: "E" }), eachKind(undefined), eachKind(null), eachKind("f"), eachKind({ name: "F" }));
console.log(list("abc"), list(undefined), list([1]));

function joinNull(p: Part | null, s: string): string {
  const u = s === "" ? p : s;
  return typeof u === "string" ? u : u === null ? "null" : u.name;
}
function joinBoth(p: Part | null | undefined, s: string): string {
  const u = s === "" ? p : s;
  return typeof u === "string" ? u : u ? u.name : String(u);
}
function joinNumber(p: Part | undefined, n: number): string {
  const u = n > 0 ? n : p;
  return typeof u === "number" ? "n" + u : u === undefined ? "undef" : u.name;
}
console.log(joinNull({ name: "d" }, ""), joinNull(null, ""), joinNull(null, "x"));
console.log(joinBoth(undefined, ""), joinBoth(null, ""), joinBoth({ name: "u" }, ""), joinBoth(null, "x"));
console.log(joinNumber(undefined, 0), joinNumber(undefined, 2), joinNumber({ name: "r" }, 0));

// The same join where only an unchecked value is absent.
const none: any = JSON.parse("null");
let missing: any;
function unchecked(p: Part, s: string): string {
  const u: Part | string = s === "" ? p : s;
  return typeof u === "string" ? u : u.name;
}
for (const v of [none, missing, { name: "ok" }] as any[]) {
  let read = "";
  try { read = unchecked(v, ""); } catch (e) { read = String(e); }
  console.log(read, "|", unchecked(v, "s"));
}
