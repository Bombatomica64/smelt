import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cs: Cursor[] = [{ column: 1 }];
const n = cs.reduce((acc, c) => ({ column: acc.column + c.column / 2 }), { column: 0.5 } as Loose);
console.log(n.column);
