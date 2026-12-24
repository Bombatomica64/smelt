import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface J { take(n: int32, s: number): number; }
interface I extends J { other(): number; }
class C implements I { take(n: int32, s: number): number { return n + s; } other(): number { return 1; } }
const c: I = new C();
console.log(c.take(1, 1.5));
