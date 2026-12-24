// A function keeps its length and its identity through every conversion to a wider type.
type Two = (a: number, b: number) => number;
interface Callback {
  (a: number, b: number): number;
}
function decl(a: number, b = 2): number {
  return a + b;
}
function three(a: number, b: number, c: number): number {
  return a + b + c;
}

// The type of each literal says less than `Two`, so it is converted, or stored as it is.
const one = (a: number) => a;
const dflt = (a: number, b = 2) => a + b;
const rest = (...xs: number[]) => xs.length;
const optional = (a: number, b?: number) => a + (b ?? 0);
const typed: Two = (a, b = 2) => a * b;
const bound = three.bind(null, 1);

function count(f: Two): number {
  return f.length;
}
function same(f: Two, g: Two): boolean {
  return f === g;
}
console.log("argument", count(one), count(dflt), count(rest), count(optional), count(typed), count(decl), count(bound));
console.log("own", one.length, dflt.length, rest.length, optional.length, typed.length, decl.length, bound.length);

// Optional results, in both absences.
function orUndefined(some: boolean): Two | undefined {
  return some ? (a) => a : undefined;
}
function orNull(some: boolean): Callback | null {
  return some ? (a, b = 1) => a + b : null;
}
console.log("optional", orUndefined(true)?.length, orUndefined(false)?.length, orNull(true)?.length, orNull(false)?.length, orNull(true)?.(1, 2));

// Containers, fields and a union arm.
const list: Two[] = [one, rest, typed];
const map = new Map<string, Two>();
map.set("one", one);
map.set("dflt", dflt);
const table: Record<string, Callback> = { one, decl };
const held: { f: Two; g?: Two } = { f: dflt, g: one };
function either(value: Two | string): number {
  return typeof value === "string" ? -1 : value.length;
}
console.log("stored", list.map((f) => f.length).join(), map.get("one")!.length, map.get("dflt")!.length, table["one"]!.length, table["decl"]!.length, held.f.length, held.g?.length, either(one), either("s"));

// The converted function is the one it was made from.
const wide: Two = one;
const callable: Callback = one;
console.log("same", same(one, one), same(wide, one), same(wide, callable), same(one, dflt), count(wide), callable.length);
