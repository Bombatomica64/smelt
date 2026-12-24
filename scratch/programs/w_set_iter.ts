import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(m: Set<Loose>): void { for (const v of m) { v.column = 7; } }
const m = new Set<Cursor>([c]);
f(m);
console.log(c.column / 2);
