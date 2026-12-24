import type { int32 } from "bun";

// `??` between an int32 record that may be absent and a literal written for a
// wider type: the literal keeps its fraction, and the record is the same object.
interface Cursor { column: int32; }
interface Loose { column: number; }

function either(c?: Cursor | null): Loose { return c ?? { column: 2.5 }; }
function nullable(c: Cursor | null): Loose { return c ?? { column: 3.5 }; }
function chain(a?: Cursor, b?: Cursor | null): Loose { return a ?? b ?? { column: 4.5 }; }
function grouped(a?: Cursor | null, b?: Cursor): Loose { return a ?? (b ?? { column: 5.5 }); }
function mixed(a?: Loose, b?: Cursor): Loose { return a ?? b ?? { column: 6.5 }; }
function maybe(c?: Cursor | null): Loose | undefined { return c ?? undefined; }
function either_of(a?: Cursor, b?: Cursor | null): Loose | null | undefined { return a ?? b; }
function wider(a?: Loose, b?: Cursor): Loose | undefined { const r = a ?? b; return r; }
function item(list: Cursor[], at: number): Loose { return list[at] ?? { column: 8.5 }; }
function entry(m: Map<string, Cursor>, key: string): Loose { return m.get(key) ?? { column: 7.5 }; }

// What the result says, and the record after a write through the result.
function through(l: Loose, c: Cursor, next: number): string {
  const read = l.column;
  l.column = next;
  return read + ">" + c.column / 2;
}
const c: Cursor = { column: 4 };
const d: Cursor = { column: 5 };
console.log(either().column, either(undefined).column, either(null).column, through(either(c), c, 6));
console.log(nullable(null).column, through(nullable(c), c, 7));
console.log(chain().column, chain(undefined, null).column, through(chain(c, d), c, 8), through(chain(undefined, d), d, 9));
console.log(grouped().column, grouped(null).column, through(grouped(c, d), c, 10), through(grouped(null, d), d, 11));
console.log(mixed().column, mixed({ column: 0.5 }).column, through(mixed(undefined, d), d, 12));
console.log(maybe()?.column, maybe(null)?.column, through(maybe(c)!, c, 13));
console.log(entry(new Map(), "a").column, through(entry(new Map([["a", c]]), "a"), c, 14));
console.log(either_of(), either_of(undefined, null), through(either_of(c, d)!, c, 15), through(either_of(undefined, d)!, d, 16));
console.log(wider()?.column, wider({ column: 0.5 })?.column, through(wider(undefined, d)!, d, 17));
console.log(item([], 0).column, item([c], 1).column, through(item([c], 0), c, 18));
const spare = either(null);
spare.column = 0.25;
console.log(spare.column, either(null).column, c.column, d.column);
