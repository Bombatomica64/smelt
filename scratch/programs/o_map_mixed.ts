import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const m = new Map<Cursor, Loose>();
m.set(c, { column: 1.5 });
console.log(m.get(c)!.column);
