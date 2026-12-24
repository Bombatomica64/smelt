import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n: int32, s: number): number { return n + s; } }
function f(c?: C): number { if (!c) return 0; return c.take(1.5, 1); }
console.log(f(new C()), f());
