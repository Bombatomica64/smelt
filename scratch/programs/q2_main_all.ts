import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function show(p: Loose): string { return "at " + p.column / 2; }
const c: Cursor = { column: 5 };
console.log("a", show(c));
const l: Loose = c;
console.log("b", l.column / 2);
const l2: Loose = { column: 0.5 };
Object.assign(l2, c);
console.log("d", l2.column / 2);
function sum(ps: Loose[]): number { let s = 0; for (const p of ps) s += p.column; return s; }
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
console.log("e", sum(cs) / 2);
const ls: Loose[] = cs.map((c) => ({ column: c.column / 2 }));
console.log("f", ls.map((l) => l.column).join());
