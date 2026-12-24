import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function f(): number { let i: int32 = 1; const y = (i = 1.5); return i + y; }
