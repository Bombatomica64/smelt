import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function own(c: Cursor): string {
  try { return String(c.column); } catch (e) { return `${e instanceof TypeError} ${(e as Error).message}`; }
}
function put(l: Loose, next: number): number { l.column = next; return l.column; }
function first(up: boolean, c: Cursor): Loose { return up ? c : { column: 0.5 }; }
function second(up: boolean, c: Cursor): Loose { return up ? { column: 0.5 } : c; }
function absent(c?: Cursor): Loose { return c ?? { column: 0.5 }; }

const c: Cursor = { column: 1 };
const l: Loose = c;
console.log(put(l, 1.5), own(c));
c.column = 2;
console.log(l.column, own(c));
console.log(put(first(true, c), 2.5), own(c));
console.log(put(second(false, c), 3.5), own(c));
console.log(put(absent(c), 4.5), own(c));
console.log(put(absent(c), 6), own(c));
