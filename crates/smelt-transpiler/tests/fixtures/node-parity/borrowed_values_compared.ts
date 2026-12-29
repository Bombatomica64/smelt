// Comparisons of parameters the function only looks at, which it borrows: of each
// kind of value, with `==`, `===` and `Object.is`, against a value, a literal and
// another parameter.

type Id = string | number;
type Point = { x: number; tag?: string };

function erased(a: unknown, b: unknown): string {
  return [a == b, a != b, a === b, Object.is(a, b), a == null, b != null, a === "x", 1 == a].join();
}
function dictionary<T>(o: Record<string, T> | Record<number, T> | object | null, n: string): string {
  if (o == null) return "none";
  return Object.keys(o).join(n);
}
function twoObjects(o: Record<string, unknown> | object, p: Record<string, unknown> | object): string {
  return [o == p, o === p, o != p].join();
}
function texts(a: string, b: string, u: Id, o?: string): string {
  return [a == b, a === b, u === a, a !== u, u == b, o === a, a == o, o == null, u === o].join();
}
function ids(a: Id, b: Id, o?: Id): string {
  return [a == b, a === b, a === o, o !== b, o == null, a === "k", 4 === b].join();
}
function lists(a: number[], b: number[], c?: number[]): string {
  return [a == b, a === b, a === c, c == null, a.length === b.length].join();
}
function records(a: Point, b: Point, c?: Point): string {
  return [a == b, a === b, c === a, a.tag === b.tag, c?.tag === a.tag, a.x == b.x].join();
}
function big(a: bigint, b: bigint, c?: bigint): string {
  return [a == b, a === b, c === a, a === 3n, a < b, a + b === 6n].join();
}
function dates(a: Date, b: Date, c?: Date): string {
  return [a == b, a === c, a <= b, a.getTime() === b.getTime(), c == null].join();
}
function symbols(a: symbol, b: symbol, c?: symbol): string {
  return [a === b, a === c, c == null].join();
}
function maps(a: Map<string, number>, b: Set<string>, c?: Map<string, number>): string {
  return [a === c, c === undefined, a.get("q") === 1, b.has("q")].join();
}
function found(xs: string[], x: string, us: Id[], u: Id): string {
  return [xs.includes(x), xs.indexOf(x), us.includes(u), us.includes(x), xs.some((y) => y === x), us.findIndex((v) => v === u)].join();
}
function chosen(kind: string, other: Id): string {
  switch (kind) {
    case "a": return "first";
    case String(other): return "other";
    default: return "none";
  }
}
function called(f: () => number, g: () => number, h?: () => number): string {
  return [f === g, f === h, h == null].join();
}

const o = { a: 1, b: 2 }, xs = [1, 2], p: Point = { x: 1, tag: "t" }, q: Point = { x: 1 }, day = new Date(5), sym = Symbol("s");
const m = new Map([["q", 1]]), set = new Set(["q"]), f = () => 1;
console.log(erased(o, o), erased(o, xs), erased("x", "x"), erased(1, "1"), erased(null, undefined), erased(NaN, NaN), erased(0, -0));
console.log(dictionary(o, "-"), dictionary(null, "-"), dictionary(xs, "+"));
console.log(twoObjects(o, o), twoObjects(o, xs));
console.log(texts("k", "k", "k", "k"), texts("k", "l", 4), texts("k", "l", "l", "m"));
console.log(ids("k", "k", "k"), ids("k", 4), ids(4, 4, "k"));
console.log(lists(xs, xs, xs), lists(xs, [1, 2]));
console.log(records(p, p, p), records(p, q), records(q, p, p));
console.log(big(3n, 3n, 3n), big(2n, 4n));
console.log(dates(day, day, day), dates(day, new Date(5)));
console.log(symbols(sym, sym, sym), symbols(sym, Symbol("s")));
console.log(maps(m, set, m), maps(m, set));
console.log(found(["a", "b"], "b", ["a", 2], 2), found(["a"], "c", [1], "a"));
console.log(chosen("a", 1), chosen("1", 1), chosen("z", "y"));
console.log(called(f, f, f), called(f, () => 1));
console.log(o, xs, p, q, day, m, set);
export {};
