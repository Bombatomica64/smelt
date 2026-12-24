import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function g(ps: Loose[]): void { ps.push({ column: 1.5 }); }
function f(ps: Loose[]): void { g(ps); }
f(cs);
console.log(cs.length);
