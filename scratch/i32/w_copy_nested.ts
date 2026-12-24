import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface D { at: Cursor; }
interface L { at: Loose; }
const d: D = { at: c };
const l: L = { ...d };
l.at.column = 7;
const m: L = { at: { column: 0.5 } };
Object.assign(m, d);
console.log(c.column / 2, m.at.column);
