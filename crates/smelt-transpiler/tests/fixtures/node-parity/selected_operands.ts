// Which operand `||`, `??`, `&&` and `?:` select, and that it comes out unchanged.
interface Named { name: string }
class Point { constructor(readonly x: number) {} }
const show = (label: string, value: unknown): void => {
  const text = typeof value === "object" && value !== null ? JSON.stringify(value) : String(value);
  console.log(`${label}: ${typeof value} ${text}`);
};
const samples: any[] = [3, 0, NaN, true, false, null, undefined, "s", "", { k: 1 }, [1, 2]];
const name = (value: unknown): string => typeof value === "object" && value !== null ? JSON.stringify(value) : typeof value === "string" ? `"${value}"` : String(value);

function strings(on: boolean, o: any, u: unknown, text: string, maybe: string | undefined): void {
  const l = name(o.n);
  show(`${l} on && o.n || "x"`, (on && o.n) || "x");
  show(`${l} o.n || "x"`, o.n || "x");
  show(`${l} o.n ?? "x"`, o.n ?? "x");
  show(`${l} on && o.n`, on && o.n);
  show(`${l} on ? o.n : "x"`, on ? o.n : "x");
  show(`${l} on ? "x" : o.n`, on ? "x" : o.n);
  show(`${l} o.n && "x"`, o.n && "x");
  show(`${l} text || o.n`, text || o.n);
  show(`${l} maybe || o.n`, maybe || o.n);
  show(`${l} maybe ?? o.n`, maybe ?? o.n);
  show(`${l} text && o.n`, text && o.n);
  show(`${l} (on && text) || o.n`, (on && text) || o.n);
  show(`${l} (on && maybe) || o.n`, (on && maybe) || o.n);
  show(`${l} u || "x"`, u || "x");
  show(`${l} u ?? "x"`, u ?? "x");
  show(`${l} on && u`, on && u);
  show(`${l} on ? u : "x"`, on ? u : "x");
  const one = (on && o.n) || "x"; show(`${l} const one`, one);
  const two = o.n || "x"; show(`${l} const two`, two);
  const three = o.n ?? "x"; show(`${l} const three`, three);
  const four = on ? o.n : "x"; show(`${l} const four`, four);
  const five = o?.n || "x"; show(`${l} const five`, five);
}
function others(on: boolean, o: any, n: number, flag: boolean, named: Named, point: Point, list: number[]): void {
  const l = name(o.n);
  show(`${l} (on && o.n) || 7`, (on && o.n) || 7);
  show(`${l} o.n || 7`, o.n || 7);
  show(`${l} o.n ?? 7`, o.n ?? 7);
  show(`${l} on ? o.n : 7`, on ? o.n : 7);
  show(`${l} n || o.n`, n || o.n);
  show(`${l} n && o.n`, n && o.n);
  show(`${l} (on && n) || o.n`, (on && n) || o.n);
  show(`${l} o.n && 7`, o.n && 7);
  show(`${l} (on && o.n) || flag`, (on && o.n) || flag);
  show(`${l} o.n || flag`, o.n || flag);
  show(`${l} flag || o.n`, flag || o.n);
  show(`${l} o.n ?? flag`, o.n ?? flag);
  show(`${l} on ? o.n : flag`, on ? o.n : flag);
  show(`${l} (on && o.n) || named`, (on && o.n) || named);
  show(`${l} o.n || named`, o.n || named);
  show(`${l} o.n ?? named`, o.n ?? named);
  show(`${l} on ? o.n : named`, on ? o.n : named);
  show(`${l} (on && o.n) || point`, (on && o.n) || point);
  show(`${l} o.n || point`, o.n || point);
  show(`${l} on ? o.n : point`, on ? o.n : point);
  show(`${l} (on && o.n) || list`, (on && o.n) || list);
  show(`${l} o.n || list`, o.n || list);
  show(`${l} o.n ?? list`, o.n ?? list);
  show(`${l} on ? o.n : list`, on ? o.n : list);
  show(`${l} (on && o.n) || null`, (on && o.n) || null);
  show(`${l} o.n || null`, o.n || null);
  show(`${l} on ? o.n : null`, on ? o.n : null);
}
// A typed operand that is no string beside a string.
function typed(on: boolean, named: Named, point: Point, id: number | string, maybe: Point | undefined): void {
  show("(on && named) || text", (on && named) || "x");
  show("named || text", named || "x");
  show("(on && point) || text", (on && point) || "x");
  show("(on && id) || text", (on && id) || "x");
  show("id || text", id || "x");
  show("id ?? text", id ?? "x");
  show("on ? id : text", on ? id : "x");
  show("on ? named : text", on ? named : "x");
  show("on ? point : text", on ? point : "x");
  show("(on && maybe) || text", (on && maybe) || "x");
  show("maybe || text", maybe || "x");
  show("maybe ?? text", maybe ?? "x");
  show("on && point", on && point);
}
function generic<T>(on: boolean, value: T, fallback: string): void {
  show("(on && value) || fallback", (on && value) || fallback);
  show("value || fallback", value || fallback);
  show("value ?? fallback", value ?? fallback);
  show("on ? value : fallback", on ? value : fallback);
  show("on && value", on && value);
}
// A union tested as a condition, by each arm's own truth.
function tested(on: boolean, id: number | string, mixed: number | string | Point): void {
  if (on && id) console.log("on && id");
  if (id && on) console.log("id && on");
  if (on && mixed) console.log("on && mixed");
  if (!on || id) console.log("!on || id");
}
// An operand TypeScript knows is a string, read through an overloaded method.
class Headers2 {
  constructor(private readonly held: Record<string, string>) {}
  get(name: string): string | undefined;
  get(): Record<string, string>;
  get(name?: string): any { return name === undefined ? this.held : this.held[name]; }
}
function overloaded(on: boolean, headers: Headers2): void {
  const origin = headers.get("origin") || "none"; show("origin", origin); show("origin length", origin.length);
  show("absent", headers.get("absent") || "none"); show("empty", headers.get("empty") || "none");
  show("absent ??", headers.get("absent") ?? "none"); show("on && origin", (on && headers.get("origin")) || "none");
  show("on ? origin", on ? headers.get("absent") : "none");
}
// `??` over an optional read, with a fallback of another kind.
interface Parts { name?: string; part?: Named; list?: string[]; twice?: string | null }
function read(p: Parts | undefined, u: unknown, o: any, part: Named | null, text: string | null, numbers: number[]): void {
  const l = name(u);
  show(`${l} p?.name ?? u`, p?.name ?? u); show(`${l} p?.name ?? o.n`, p?.name ?? o.n);
  show(`${l} p?.twice ?? u`, p?.twice ?? u); show(`${l} p?.part ?? u`, p?.part ?? u);
  const held = p?.name ?? u; show(`${l} held`, held);
  show("p?.name ?? part", p?.name ?? part); show("p?.part ?? text", p?.part ?? text);
  const list = p?.list ?? numbers; show("p?.list ?? numbers", list);
  numbers.push(3); console.log("one list", list === numbers, list.length);
}
function missed(texts: string[], at: number, o: any): void { show("texts[at] ?? o.n", texts[at] ?? o.n); }
// The source gives the result a type: nothing to widen where it fits.
function asked(on: boolean, o: any): string { return (on && o.s) || "none"; }
function askedNumber(on: boolean, o: any): number { return (on && o.i) || 7; }
for (const on of [true, false]) for (const n of samples) {
  strings(on, { n }, n, "t", undefined);
  strings(on, { n }, n, "", "m");
  others(on, { n }, 2, true, { name: "a" }, new Point(1), [9]);
  others(on, { n }, 0, false, { name: "a" }, new Point(1), [9]);
}
for (const on of [true, false]) {
  typed(on, { name: "a" }, new Point(1), 5, new Point(2)); typed(on, { name: "a" }, new Point(1), "five", undefined); typed(on, { name: "a" }, new Point(1), 0, undefined);
  generic(on, 5, "f"); generic(on, 0, "f"); generic(on, true, "f"); generic<Point | null>(on, null, "f"); generic(on, new Point(3), "f"); generic(on, "g", "f");
  for (const id of [5, 0, NaN, "s", ""]) tested(on, id, id); tested(on, 1, new Point(4));
  overloaded(on, new Headers2({ origin: "here", empty: "" }));
  for (const u of [4, null, undefined, { k: 1 }]) {
    read(on ? { name: "n", part: { name: "a" }, list: ["l"], twice: "t" } : undefined, u, { n: u }, { name: "b" }, "x", [1, 2]);
    read({ twice: null }, u, { n: u }, null, null, []);
    missed(["a"], on ? 0 : 5, { n: u });
  }
  show("asked", asked(on, { s: "own" })); show("asked empty", asked(on, { s: "" })); show("asked number", askedNumber(on, { i: 4 }));
}

// The left operand is read once, where the expression is written: after the
// operands to its left, and only when an enclosing `&&` or `||` gets to it.
let reads = 0;
class Level {
  get value(): number {
    reads += 1;
    return reads;
  }
}
const level = new Level();
console.log("in place", reads, level.value > 0 && "x", reads);
console.log("in place number", level.value, reads, level.value && 7, reads);
console.log("not reached", reads < 0 && (level.value && "x"), reads);

// Read in place, the left operand of a loop's body is this turn's value.
function pushed(lists: (number[] | undefined)[], n: number): string {
  lists.forEach((list) => list && list.push(n));
  return lists.map((list) => list?.length ?? "none").join();
}
console.log("in a loop", pushed([[1], undefined, []], 5));

// A record read that finds nothing is still absent on the right of an operand
// that is bound first.
const table: Record<string, string> = { a: "x" };
function missing(first: string, key: string): boolean[] {
  const either = first || table[key];
  const both = first && table[key];
  return [either === undefined, both === undefined, (first && table[key]) === undefined];
}
console.log("record miss", missing("", "zz"), missing("own", "zz"), missing("own", "a"));

// The left side of `??` runs even where its type says it is always absent.
const ran: string[] = [];
function noted<T>(tag: string, value: T): T {
  ran.push(tag);
  return value;
}
console.log(noted("a", null) ?? noted("b", false), noted("c", undefined) ?? noted("d", null) ?? noted("e", 1));
const nothing = null;
console.log(nothing ?? noted("f", "kept"), ran.join(""));
