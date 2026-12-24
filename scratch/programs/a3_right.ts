import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { scale(s: number, n: int32): number { return s * n; } }
const c = new C();
console.log(c.scale(1.5, 2));
