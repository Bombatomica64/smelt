import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = cs.map((c) => ({ column: c.column / 2 }));
console.log(ls.map((l) => l.column).join());
