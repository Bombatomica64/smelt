import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const m = new Map<string, Cursor>();
m.set("a", c);
const ls: Loose[] = [...m.values()].map((x) => ({ column: x.column / 2 }));
m.forEach((v, k) => { console.log(k, v.column / 2); });
for (const [k, v] of m) { console.log(k, v.column / 4); }
m.delete("a");
console.log(ls[0].column, m.size);
