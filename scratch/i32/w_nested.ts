import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface D { at: Cursor; }
interface L { at: Loose; }
const d: D = { at: c };
function f(l: L): void { l.at.column = 7; }
f(d);
console.log(c.column / 2);
