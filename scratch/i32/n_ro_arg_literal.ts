import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
function sum(ps: Loose[]): number { let s = 0; for (const p of ps) { s += p.column; } return s; }
console.log(sum([c, { column: 0.5 }]), sum([...cs]));
