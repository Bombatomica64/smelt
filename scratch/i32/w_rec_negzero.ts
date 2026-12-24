import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(p: Loose): number { p.column = -0; return 1 / p.column; }
console.log(f(c));
