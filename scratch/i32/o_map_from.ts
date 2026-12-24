import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const m = new Map(cs.map((c) => [c.column, { column: c.column / 2 }]));
console.log(m.get(1)!.column);
