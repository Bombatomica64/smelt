import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const l: Loose = { column: 1.5 };
const ls: Loose[] = [l, { column: 2.5 }];
const r = ls.reduce((a: Cursor, x): Cursor => { const n: int32 = a.column; return { column: n }; }, l);
console.log(r.column);
