import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function show(p: Loose): number { return p.column / 2; }
const l: Loose = { column: 1 };
l.column = 1.5;
console.log(show(c), show(l));
