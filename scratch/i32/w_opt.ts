import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface M { column?: int32; }
interface O { column?: number; }
const m: M = {};
function f(o: O): void { o.column = 7; }
f(m);
console.log(m.column, JSON.stringify(m));
