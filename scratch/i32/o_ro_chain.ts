import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function g(p: Loose): number { return p.column / 2; }
function f(p: Loose): number { return g(p) + g(p); }
console.log(f(c));
