import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface D { at: Cursor; }
interface L { at: Loose; }
const d: D = { at: c };
function f(l: L): number { l.at = { column: 1.5 }; return l.at.column; }
console.log(f(d), JSON.stringify(d));
