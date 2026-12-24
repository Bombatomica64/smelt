import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface Named extends Cursor { name: string; }
class C { take(p: Cursor): number { return p.column / 2; } }
const n: Named = { column: 3, name: "a" };
console.log(new C().take(n));
