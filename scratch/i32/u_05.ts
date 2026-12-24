import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { n: int32 = 0; next(): number { return this.n++; } }
