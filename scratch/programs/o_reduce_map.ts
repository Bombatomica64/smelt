import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const m = cs.reduce((acc, c) => { acc[String(c.column)] = { column: c.column / 2 }; return acc; }, {} as Record<string, Loose>);
console.log(m["1"].column);
