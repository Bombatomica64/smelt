import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n: int32): number { return n / 2; } }
const c = new C();
const up = "ab".length > 1;
console.log(c.take(up ? 1 : 2));
