import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(p: Loose): void { p.column = 1.5; }
f(c);
const n: int32 = c.column;
console.log(n);
