import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const l: Loose = { column: 1.5 };
const ls: Loose[] = [l, { column: 2.5 }];
function f(p: Loose): void { let q: Loose | null = null; q = p; if (q) { q.column = 1.5; } }
f(c);
console.log(c.column);
