import type { int32 } from "bun";

// `up ? cursor : { column: 1.5 }` as an argument or a list item: the literal
// keeps its own type until the parameter or the list takes it.
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };

class Reader {
  first: number;
  constructor(l: Loose) { this.first = l.column; }
  read(l: Loose): string { return this.first + ">" + l.column; }
}
function read(l: Loose): number { return l.column; }
function items(up: boolean): Loose[] {
  const list: Loose[] = [up ? cursor : { column: 1.5 }];
  list.push(up ? cursor : { column: 2.5 });
  return list;
}
for (const up of [true, false]) {
  console.log(read(up ? cursor : { column: 1.5 }), read(up ? { column: 3.5 } : cursor));
  console.log(new Reader(up ? cursor : { column: 2.5 }).read(up ? { column: 3.5 } : cursor));
  const list = items(up);
  console.log(list[0].column, list[1].column);
}
