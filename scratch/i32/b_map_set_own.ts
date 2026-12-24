import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(m: Map<string, Loose>): number { m.set("b", { column: 1.5 }); return m.size; }
const m = new Map<string, Cursor>([["a", c]]);
console.log(f(m));
