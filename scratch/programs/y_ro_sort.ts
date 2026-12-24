import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const l: Loose = { column: 1.5 };
const ls: Loose[] = [l, { column: 2.5 }];
function f(ps: Loose[]): number { ps.sort((a, b) => b.column - a.column); return ps[0].column; }
f(cs);
console.log(cs[0].column);
