import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(n: int32): number { return n / 2; } }
const c = new C();
for (let i = 0; i < 3; i++) { console.log(c.take(i)); }
