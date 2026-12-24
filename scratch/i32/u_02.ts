import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function f(): number { let i: int32 = 2147483647; return i++; }
