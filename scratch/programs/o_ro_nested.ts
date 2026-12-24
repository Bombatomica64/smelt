import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface Doc { at: Cursor; }
interface LDoc { at: Loose; }
const d: Doc = { at: { column: 3 } };
function f(l: LDoc): number { return l.at.column / 2; }
console.log(f(d));
