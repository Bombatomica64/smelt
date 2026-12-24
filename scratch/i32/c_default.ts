import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n: int32 = 4, s: number = 0.5): number { return n + s; } }
const c = new C();
console.log(c.take(), c.take(2), c.take(undefined, 1), c.take(3, 0.25));
