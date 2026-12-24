import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
function f(ps: Loose[]): number { const x = ps.find((p) => p.column > 1); return x ? x.column / 4 : 0; }
console.log(f(cs));
