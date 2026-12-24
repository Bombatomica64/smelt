import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface I { take(n: int32, s: number): number; }
class C implements I { take(n: int32, s: number): number { return n + s; } }
function f(c?: I): number { return c?.take(1, 1.5) ?? 0; }
console.log(f(new C()), f());
