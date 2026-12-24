import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function f(p: Loose): number { return Object.keys(p).length + Object.values(p)[0] / 2; }
console.log(f(c));
