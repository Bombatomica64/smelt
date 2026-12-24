import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class V { x: int32 = 1; add(o: V): number { return this.x + o.x; } scale(k: number): number { return this.x * k; } }
const v = new V();
console.log(v.add(new V()), v.scale(1.5));
