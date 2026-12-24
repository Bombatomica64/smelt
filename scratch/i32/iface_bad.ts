import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface I { take(n: int32, s: number): number; }
class C implements I { take(n: int32, s: number): number { return n + s; } }
const c: I = new C();
console.log(c.take(1.5, 1));
