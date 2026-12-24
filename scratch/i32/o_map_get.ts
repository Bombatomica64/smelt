import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const m = new Map<string, Cursor>([["a", { column: 1 }]]);
m.set("b", c);
console.log(m.get("a")!.column / 2, m.has("b"), m.size);
