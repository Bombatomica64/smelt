import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(p: Loose, n: number): number { return n > 0 ? f(p, n - 1) + p.column / 2 : 0; }
console.log(f(c, 3));
