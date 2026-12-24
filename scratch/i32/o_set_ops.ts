import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const s = new Set<Cursor>(cs);
s.add(c);
console.log(s.has(c), s.size, [...s].map((x) => ({ column: x.column / 2 }))[2].column);
s.delete(c);
for (const x of s) { console.log(x.column / 2); }
