import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class P { column: int32 = 3; }
class Q extends P { extra = 1; }
class C { take(p: P): number { return p.column / 2; } }
const c = new C();
console.log(c.take(new P()), c.take(new Q()));
