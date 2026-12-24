import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class V { x: int32 = 1; set(n: int32): V { this.x = n; return this; } }
const v = new V();
v.set(4);
console.log(v.x / 8);
