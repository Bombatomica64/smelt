import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
class V { scale: number = 2; show(p: Loose): number { return p.column / this.scale; } }
console.log(new V().show(c));
