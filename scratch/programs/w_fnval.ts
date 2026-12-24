import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const g = (p: Loose): number => p.column / 2;
const h: (p: Cursor) => number = g;
console.log(h(c));
