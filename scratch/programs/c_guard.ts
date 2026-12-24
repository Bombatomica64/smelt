import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n: int32): number { return n / 2; } }
const c = new C();
function f(i: int32): number { if (i < 10) { return c.take(i + 1); } return 0; }
console.log(f(3));
