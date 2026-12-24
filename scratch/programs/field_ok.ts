import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { at: int32 = 3; take(n: int32, s: number): number { return n + s + this.at; } }
const c = new C();
console.log(c.take(1, 1.5));
