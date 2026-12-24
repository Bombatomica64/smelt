import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take<T>(n: int32, s: T): string { return n + String(s); } }
const c = new C();
console.log(c.take(1.5, 1));
