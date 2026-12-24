import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n: int32): number { return n / 2; } }
const c = new C();
console.log(c.take(-3), c.take(+3));
