import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const r: Record<string, Cursor> = { a: c };
r["b"] = { column: 2 };
console.log(Object.keys(r).length, Object.values(r).map((x) => ({ column: x.column / 4 }))[0].column, Object.entries(r)[1][1].column / 4);
