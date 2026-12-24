import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function f(n: number): number { let i: int32 = 0; let c = 0; while (i < 2147483647) { c += (i++) + (i++); if (c > n) break; } return i; }
