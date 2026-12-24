import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const m = new Map(cs.map((x): [number, Cursor] => [x.column, x]));
const half = [...m.entries()].map(([k, v]) => ({ column: v.column / 2 + k }));
console.log(m.size, half[1].column);
