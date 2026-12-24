import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

function sum(ps: Loose[]): number { let s = 0; for (const p of ps) s += p.column; return s; }
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
console.log(sum(cs) / 2);
