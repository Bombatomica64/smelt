import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C<T> { constructor(public v: T) {} take(n: int32, s: number): number { return n + s; } }
const c = new C<string>("a");
console.log(c.take(1, 1.5));
