import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const l0: Loose = { column: 0.5 };
l0.column = 2.5;
const n: number[] = [];
n.push(1);
const l: Loose = c;
console.log(l.column / 2 + l0.column + n.length);
