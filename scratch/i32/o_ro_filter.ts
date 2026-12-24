import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(ps: Loose[]): number { return ps.filter((p) => p.column > 1.5).map((p) => p.column / 4)[0]; }
console.log(f(cs));
