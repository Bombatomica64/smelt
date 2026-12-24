import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class S { set v(x: int32) { console.log(x); } }
new S().v = 1.5;
