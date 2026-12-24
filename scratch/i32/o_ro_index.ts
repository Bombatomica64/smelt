import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(ps: Loose[]): number { let s = 0; for (let i = 0; i < ps.length; i++) { s += ps[i].column / 2; } return s; }
console.log(f(cs));
