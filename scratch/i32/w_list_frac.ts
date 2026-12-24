import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(ps: Loose[]): number { ps[0].column = 1.5; return ps[0].column; }
console.log(f(cs), JSON.stringify(cs));
