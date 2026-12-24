import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { static take(n: int32, s: number): number { return n + s; } }
console.log(C.take(1.5, 1));
