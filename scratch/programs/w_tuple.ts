import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(t: [Loose, number]): void { t[0].column = 7; }
const t: [Cursor, number] = [c, 1];
f(t);
console.log(c.column / 2);
