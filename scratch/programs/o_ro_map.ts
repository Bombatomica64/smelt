import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(ps: Loose[]): string { return ps.map((p) => p.column / 2).join(); }
console.log(f(cs));
