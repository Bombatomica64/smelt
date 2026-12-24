import type { int32 } from "bun";

// A record with an `int32`, rebuilt from an erased value by the conversion its
// type carries: as an argument of a method called on an erased receiver, as the
// type argument of a generic call, inside another record and inside a list.
interface Cursor { column: int32; }
interface Maybe { column?: int32; other: int32 | null; name: string; }
interface Row { row: int32; }
interface Outer { at: Cursor; name: string; }

class Store {
  items: Cursor[] = [];
  push(c: Cursor): this { this.items.push(c); return this; }
  sum(): number { return this.items.reduce((total, c) => total + c.column, 0); }
  text(): string { return JSON.stringify(this.items); }
}
class Notes {
  lines: string[] = [];
  maybe(m: Maybe): this { this.lines.push(`${m.column} ${m.other} ${m.name}`); return this; }
  outer(o: Outer): this { this.lines.push(`${o.at.column / 2} ${o.name}`); return this; }
  all(cs: Cursor[]): this { this.lines.push(cs.map((c) => c.column / 2).join()); return this; }
}
function same<T>(value: T): T { return value; }
function last<T>(values: T[]): T { return values[values.length - 1]; }

const store = new Store();
console.log(store.push({ column: 5 }).push({ column: 2 }).sum(), store.text());
console.log(store.push({ column: -2147483648 }).push({ column: 2147483647 }).text());
const notes = new Notes();
notes.maybe({ column: 1, other: null, name: "a" }).maybe({ other: 2, name: "b" });
notes.outer({ at: { column: 3 }, name: "c" }).outer({ at: { column: 7 }, name: "d" });
notes.all([{ column: 1 }]).all([{ column: 2 }, { column: 3 }]);
console.log(notes.lines.join("|"));
const r: Row = { row: 9 };
console.log(same(r).row / 2, last([r, { row: 11 }]).row / 2);

// An `int32` argument of a method called on an erased receiver.
class Sum {
  total: number = 0;
  add(n: int32): this { this.total += n; return this; }
  maybe(n?: int32): this { this.total += n ?? 100; return this; }
}
console.log(new Sum().add(5).add(2).maybe(3).maybe().total);
