import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(m: Set<Loose>, l: Loose): boolean { return m.has(l); }
const m = new Set<Cursor>(cs);
console.log(f(m, cs[0]), f(m, c));
