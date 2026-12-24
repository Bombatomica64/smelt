import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class B { take(n: int32, s: number): number { return n + s; } }
class C extends B { go(): number { return super.take(1.5, 1); } }
const c = new C();
console.log(c.go());
