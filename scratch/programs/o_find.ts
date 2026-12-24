import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const f = cs.find((c) => c.column === 2);
console.log(f ? f.column / 4 : 0, cs.findIndex((c) => c.column === 2), cs.some((c) => c.column > 1.5), cs.every((c) => c.column > 1.5));
