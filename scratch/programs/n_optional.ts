import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const f = cs.find((x) => x.column > 9);
const l: Loose = f ? { column: f.column / 2 } : { column: 0.5 };
const o: Loose = { column: f?.column ?? 0.25 };
console.log(l.column, o.column);
