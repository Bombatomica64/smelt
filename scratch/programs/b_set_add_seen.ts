import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(m: Set<Loose>): void { m.add({ column: 1.5 }); }
const m = new Set<Cursor>(cs);
f(m);
console.log(m.size);
