import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(m: Map<string, Loose>): number { let s = 0; for (const [, v] of m) { s += v.column / 2; } return s; }
const m = new Map<string, Cursor>([["a", c]]);
console.log(f(m));
