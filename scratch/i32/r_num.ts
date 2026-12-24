import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(p: Cursor): number { return p.column / 2; } }
function three(): number { return 3; }
console.log(new C().take({ column: three() }));
