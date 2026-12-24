import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
class V { n: int32 = 0; put(a: number, n: int32): number { this.n = n; return a; } take(r: Cursor, l: Loose): number { return r.column + l.column; } }
const v = new V();
console.log(v.put(1.5, 3), v.n / 2, v.take(c, ls[0]), v.take(c, { column: 0.5 }));
