import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { at: int32 = 1; take(n: int32): number { this.at = n; return n / 2; } }
const c = new C();
const n: int32 = 7;
console.log(c.take(n), c.take(c.at), c.take((n + 1) | 0), c.take("abc".length));
