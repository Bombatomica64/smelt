import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const out: number[] = [];
cs.forEach((c, i) => { out.push(c.column / 2 + i); });
console.log(out.join());
