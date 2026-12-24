import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const xs = Array.from(cs, (c) => ({ column: c.column / 2 }));
console.log(xs[0].column);
