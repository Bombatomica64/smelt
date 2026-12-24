import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
class V { half: number; constructor(p: Loose) { this.half = p.column / 2; } }
console.log(new V(c).half);
