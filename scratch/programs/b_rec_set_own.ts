import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(m: Record<string, Loose>): number { m["b"] = { column: 1.5 }; return Object.keys(m).length; }
const m: Record<string, Cursor> = { a: c };
console.log(f(m));
