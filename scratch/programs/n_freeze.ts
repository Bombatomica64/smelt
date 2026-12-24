import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const t: readonly [Cursor, Loose] = Object.freeze([c, ls[0]] as [Cursor, Loose]);
console.log(t[0].column / 2, t[1].column);
