import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const out: Loose[] = [];
cs.forEach((c) => { out.push({ column: c.column / 2 }); });
console.log(out[0].column, out.length);
