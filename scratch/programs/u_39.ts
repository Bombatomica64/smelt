import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function f(n: number): number { let m = 1; m = n; const a: int32 = m; return a; }
