import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface Other { column: int32; row: int32; }
class C { take(p: Cursor): number { return p.column / 2; } }
const n: Other = { column: 3, row: 4 };
console.log(new C().take(n));
