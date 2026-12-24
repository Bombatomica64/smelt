import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(p: Cursor): number { return p.column / 2; } }
const up = "ab".length > 1;
const a: Cursor = { column: 3 };
console.log(new C().take(up ? { column: 1 } : { column: 2 }), new C().take(up ? a : { column: 2 }));
