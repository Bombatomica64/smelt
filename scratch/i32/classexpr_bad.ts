import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const C = class { take(n: int32, s: number): number { return n + s; } };
const c = new C();
console.log(c.take(1.5, 1));
