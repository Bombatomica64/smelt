import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function f(i: int32): void { if (i < 10 && (i = 2147483647) > 0) { i = i + 1; } }
