import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(m: Map<string, Loose>): number { const v = m.get("a")!; v.column = 1.5; return m.get("a")!.column; }
const m = new Map<string, Cursor>([["a", c]]);
console.log(f(m), JSON.stringify(c));
