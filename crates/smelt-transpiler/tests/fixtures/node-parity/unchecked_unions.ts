// A `null` or `undefined` the program asserts into a union that has no arm for it
// is stored in a property, a list, a map, a variable or a result, and moves on.
export {};
function attempt(name: string, read: () => unknown): void {
  try { console.log(name, read()); } catch (error) { console.log(name, error instanceof TypeError ? "TypeError" : `other ${error}`); }
}
const hole: any = null;
const gone: any = undefined;
type Value = string | number[];
interface Holder { v: Value; w?: Value }
class Cell {
  v: Value;
  constructor(v: Value) { this.v = v; }
  size(): number { return typeof this.v === "string" ? this.v.length : this.v.length * 10; }
  text(): string { return `${this.v}`; }
}
function show(v: Value): string { return typeof v === "string" ? "text" : Array.isArray(v) ? "list" : "neither"; }
function keep(h: Holder): Holder { h.w = h.v; return h; }
const held: Holder = { v: hole };
attempt("same", () => keep(held) === held);
attempt("w", () => [held.w === null, held.w === undefined, held.w == null, "w" in held]);
attempt("show", () => [show(held.v), show("a"), show([1])]);
attempt("typeof", () => [typeof held.v, !held.v, !!held.v, String(held.v), `${held.v}`]);
attempt("length", () => held.v.length);
attempt("call", () => (held.v as string).toUpperCase());
attempt("cell", () => new Cell(held.v).size());
attempt("cell text", () => new Cell(held.v).text());
attempt("cell ok", () => [new Cell("abc").size(), new Cell([1, 2]).size()]);
const all: Value[] = ["x", hole, [1, 2]];
attempt("map", () => all.map(show).join());
attempt("filter", () => all.filter((v) => v !== null).length);
attempt("includes", () => [all.includes(null as any), all.indexOf("x"), all.length]);
attempt("json", () => JSON.stringify(all));
attempt("print", () => all);
attempt("sizes", () => all.map((v) => v.length));
let seen = 0;
for (const v of all) { if (v === null) { seen++; continue; } if (typeof v === "string") seen += 10; else seen += 100 * v.length; }
attempt("seen", () => seen);
const alias = all; alias.push("late");
attempt("alias", () => [all.length, all[3]]);
interface A { kind: "a"; n: number }
interface B { kind: "b"; s: string }
type Node2 = A | B;
const nodes: Node2[] = [{ kind: "a", n: 1 }, hole, { kind: "b", s: "z" }];
function read(n: Node2): string { switch (n.kind) { case "a": return `a${n.n}`; case "b": return `b${n.s}`; } }
attempt("nodes", () => nodes.map((n) => (n ? read(n) : "gap")).join());
attempt("nodes bad", () => nodes.map(read).join());
attempt("kind", () => nodes[1]!.kind);
attempt("spread", () => ({ ...nodes[1] }));
const byName = new Map<string, Node2>([["k", nodes[1]!]]);
attempt("map get", () => [byName.get("k") === null, byName.get("q") === undefined, byName.size]);
function first<T>(items: T[]): T | undefined { return items[0]; }
const mixed: (string | number)[] = [hole, 1];
attempt("generic", () => [first(mixed) === null, first(mixed) ?? "none"]);
attempt("sum", () => (mixed[0] as number) + 1);
let slot: string | number = "s";
slot = hole;
attempt("slot", () => [slot === null, slot === ("s" as any)]);
const wide: string | number | boolean = mixed[0]!;
attempt("wide", () => [wide === null, typeof wide]);
const later: Record<string, string | number> = { a: hole, b: 2 };
attempt("entries", () => Object.entries(later).map(([k, v]) => `${k}:${v}`).join());
const [head, ...rest] = mixed;
attempt("pattern", () => [head === null, rest.length]);
const { v: inner } = held;
attempt("inner", () => inner === null);
attempt("prop union", () => { const h: { v: string | number[] } = { v: hole }; return [h.v === null, JSON.stringify(h)]; });
attempt("elem union", () => { const h: (string | number)[] = [hole, 1, "c"]; return [h[0] === null, h.length]; });
attempt("assign union", () => { const h: { v: string | number[] } = { v: "a" }; h.v = hole; return [h.v === null, JSON.stringify(h)]; });
attempt("push union", () => { const h: (string | number)[] = [1]; h.push(hole); return [h[1] === null, h.length]; });
attempt("map union", () => { const h = new Map<string, string | number>(); h.set("k", hole); return [h.get("k") === null, h.size]; });
attempt("dict union", () => { const h: Record<string, string | number> = {}; h.k = hole; return [h.k === null, JSON.stringify(h)]; });
attempt("local union", () => { const h: string | number = hole; return [h === null]; });
attempt("return union", () => { const f = (): string | number => hole; return [f() === null]; });
attempt("prop gone", () => { const h: { v: string | number[] } = { v: gone }; return [h.v === undefined, JSON.stringify(h)]; });
const h: { v: Node2 } = { v: nodes[1]! };
console.log(h.v === null);
const one: Node2 = nodes[1]!;
console.log(one === null);
const m = new Map<string, Node2>();
m.set("k", nodes[1]!);
console.log(m.get("k") === null);
const list: Node2[] = [nodes[1]!, nodes[0]!];
console.log(list[0] === null);
const pair: [string, Node2] = ["k", nodes[1]!];
console.log(pair[1] === null);

// A union no such value reaches keeps its type.
type Plain = boolean | string[];
function plain(v: Plain): number { return typeof v === "boolean" ? 0 : v.length; }
const flags: Plain[] = [true, ["a", "b"]];
console.log(flags.map(plain));
