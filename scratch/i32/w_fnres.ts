import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const g = (): Cursor => c;
const h: () => Loose = g;
h().column = 7;
console.log(c.column / 2);
