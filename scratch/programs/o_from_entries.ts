import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const r = Object.fromEntries(cs.map((x) => ["k" + x.column, { column: x.column / 2 }]));
console.log(r["k1"].column);
