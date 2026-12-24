import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const l: Loose = { column: 1.5 };
const ls: Loose[] = [l, { column: 2.5 }];
function f(c: Cursor): number { const m: Loose = { column: 1.5 }; const r = Object.assign(m, c); m.column = 0.5; const x: int32 = r.column; return x; }
console.log(f(c));
