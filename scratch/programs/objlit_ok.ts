import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface I { take(n: int32, s: number): number; }
const c: I = { take(n: int32, s: number): number { return n + s; } };
console.log(c.take(1, 1.5));
