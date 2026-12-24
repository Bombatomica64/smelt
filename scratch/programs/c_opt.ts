import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n?: int32): number { return n ?? 0.5; } }
const c = new C();
console.log(c.take(), c.take(2), c.take(undefined));
