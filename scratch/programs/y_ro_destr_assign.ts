import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const l: Loose = { column: 1.5 };
const ls: Loose[] = [l, { column: 2.5 }];
function f(p: Loose): void { [p.column] = [1.5]; ({ column: p.column } = { column: 2.5 }); }
f(c);
console.log(c.column);
