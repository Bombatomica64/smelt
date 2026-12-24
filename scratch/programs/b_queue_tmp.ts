import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(ps: Loose[]): number { ps.push({ column: 0.5 }); let s = 0; for (const p of ps) { s += p.column; } return s; }
console.log(f(cs.slice()), f([...cs]), f(cs.filter((x) => x.column > 1)), cs.length);
