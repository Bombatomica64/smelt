import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
function* walk(): Generator<[Cursor, Loose]> { yield [c, ls[0]]; }
for (const [a, b] of walk()) { console.log(a.column / 2, b.column); }
