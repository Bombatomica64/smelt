import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const r = ls.map((x): Cursor => ({ column: Math.floor(x.column) | 0 }));
r.push(...cs);
console.log(r.map((x) => x.column).join(), ls.slice().reverse()[0].column);
