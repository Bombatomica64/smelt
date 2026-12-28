// A typed property read inside a `try`, after a wider view left a string there.
interface Point { x: number; tag: string }
interface Wide { x: number | string; tag: string }
interface Narrow { x: number }
interface Slot<T> { v: T }
interface Row { cells: number[]; at: Point }

function widen(o: Wide): void { o.x = "s"; }
function put<T>(slot: Slot<T>, next: T): void { slot.v = next; }
function kindOf(error: unknown): string { return error instanceof TypeError ? "TypeError" : "other"; }
function fresh(): Point { const made: Point = { x: 1, tag: "p" }; widen(made); return made; }

// Read as a statement, an argument, a condition and an operand.
function added(p: Point): string { try { const n = p.x + 1; return `${n}`; } catch (e) { return kindOf(e); } }
function returned(p: Point): number | string { try { return p.x * 1; } catch (e) { return kindOf(e); } }
function tested(p: Point): string { try { if (p.x > 0) return "yes"; return "no"; } catch (e) { return kindOf(e); } }
function logged(p: Point): void { try { console.log("read", p.x * 1); } catch (e) { console.log("logged", kindOf(e)); } }
function stored(p: Point): string {
  const q: Point = { x: 0, tag: "q" };
  try { q.x = p.x; } catch (e) { return `${kindOf(e)} ${q.x * 1}`; }
  return `${q.x * 1}`;
}
function counted(p: Point): string {
  let n = 0;
  try { while (n < p.x) { n += 1; if (n === 2) widen(p); } } catch (e) { return `${kindOf(e)} after ${n}`; }
  return `${n}`;
}
// A property no view declares wider.
function tagged(p: Point): string { try { return p.tag; } catch (e) { return kindOf(e); } }
// Through another view, a list, a nested record, a closure, an optional.
function narrow(p: Narrow): string { try { return `${p.x * 2}`; } catch (e) { return kindOf(e); } }
function listed(ps: Point[]): string { try { return `${ps[0].x - 1}`; } catch (e) { return kindOf(e); } }
function nested(row: Row): string { try { return `${row.at.x * 1}`; } catch (e) { return kindOf(e); } }
function optional(p?: Point): string { try { const x = p?.x; return x === undefined ? "none" : `${x + 1}`; } catch (e) { return kindOf(e); } }
function captured(p: Point): string { const read = (): string => { try { return `${p.x * 1}`; } catch (e) { return kindOf(e); } }; return read(); }
function taken(p: Point): string { try { const { x } = p; return `${x}`; } catch (e) { return kindOf(e); } }
// `finally`, a rethrow, and an outer `try`.
function finished(p: Point): string { try { return `${p.x * 1}`; } catch (e) { return kindOf(e); } finally { console.log("finally"); } }
function passed(p: Point): string {
  try { try { return `${p.x * 1}`; } finally { console.log("inner"); } } catch (e) { return `outer ${kindOf(e)}`; }
}
function* each(p: Point): Generator<string> { try { yield `${p.x * 1}`; } catch (e) { yield kindOf(e); } }
async function later(p: Point): Promise<string> { try { await Promise.resolve(); return `${p.x * 1}`; } catch (e) { return kindOf(e); } }

for (const make of [(): Point => ({ x: 3, tag: "plain" }), fresh]) {
  console.log(added(make()), returned(make()), tested(make()), stored(make()), counted(make()));
  logged(make());
  console.log(narrow(make()), listed([make()]), nested({ cells: [], at: make() }));
  console.log(optional(make()), optional(), captured(make()), taken(make()));
  console.log(finished(make()), tagged(make()));
  console.log(passed(make()));
  console.log([...each(make())].join());
}

// Written again, the property is a number again.
const again = fresh();
again.x = 5;
console.log(added(again));

// A generic record at a wider argument.
interface Held { v: number }
const held: Held = { v: 1 };
put<number | string>(held, "s");
try { console.log("slot", held.v + 1); } catch (e) { console.log("slot", kindOf(e)); }

// A list written through a wider one.
const items: number[] = [1, 2];
function spoil(xs: unknown[]): void { xs[0] = "s"; }
spoil(items);
try { console.log("item", items[0] + 1); } catch (e) { console.log("item", kindOf(e)); }
const row: Row = { cells: [1], at: fresh() };
spoil(row.cells);
try { console.log("cell", row.cells[0] + 1); } catch (e) { console.log("cell", kindOf(e)); }

later(fresh()).then((text) => console.log("later", text));
