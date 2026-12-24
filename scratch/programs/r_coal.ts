import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(p: Cursor): number { return p.column / 2; } }
function f(p?: Cursor): number { return new C().take(p ?? { column: 2 }); }
console.log(f(), f({ column: 3 }));
