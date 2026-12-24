import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
abstract class B { abstract take(n: int32, s: number): number; }
class C extends B { take(n: int32, s: number): number { return n + s; } }
const c: B = new C();
console.log(c.take(1.5, 1));
