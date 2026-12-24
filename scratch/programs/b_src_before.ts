import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const all: Cursor[] = [];
for (const x of cs) { all.push(x); }
all.push(c);
const ls: Loose[] = all;
console.log(ls.map((l) => l.column / 2).join());
