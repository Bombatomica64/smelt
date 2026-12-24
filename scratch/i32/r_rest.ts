import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n: int32, ...rest: number[]): number { return n + rest.length; } }
const c = new C();
console.log(c.take(1, 1.5, 2.5), c.take(1));
