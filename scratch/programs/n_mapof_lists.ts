import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const m = new Map<string, Cursor[]>();
const g = m.get("a") ?? [];
g.push(c);
m.set("a", g);
const r = [...m].map(([k, v]) => ({ k, column: v.length / 2 + v[0].column }));
console.log(r[0].column, r[0].k);
