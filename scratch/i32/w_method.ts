import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
class V { put(p: Loose): void { p.column = 7; } }
new V().put(c);
console.log(c.column / 2);
