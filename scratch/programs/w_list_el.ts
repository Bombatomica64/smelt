import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(ps: Loose[]): void { ps[0].column = 7; for (const p of ps) { p.column += 1; } }
f(cs);
console.log(cs[0].column / 2, cs[1].column);
