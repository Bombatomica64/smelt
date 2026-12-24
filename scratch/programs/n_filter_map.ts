import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const r = cs.filter((x) => x.column > 1).map((x) => ({ column: x.column / 4 })).concat(ls);
console.log(r.map((x) => x.column).join());
