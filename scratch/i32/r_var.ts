import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(p: Cursor): number { return p.column / 2; } }
const c = new C();
const cs: Cursor[] = [{ column: 3 }];
const m = new Map<string, Cursor>();
m.set("a", cs[0]);
console.log(c.take(cs[0]), c.take(m.get("a")!), cs.map((x) => c.take(x)).join());
