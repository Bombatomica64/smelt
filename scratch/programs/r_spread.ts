import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(p: Cursor): number { return p.column / 2; } }
const a: Cursor = { column: 3 };
console.log(new C().take({ ...a }), new C().take({ ...a, column: 4 }));
