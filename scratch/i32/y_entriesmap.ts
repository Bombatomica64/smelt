import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const l: Loose = { column: 1.5 };
const ls: Loose[] = [l, { column: 2.5 }];
const m = new Map<string, Loose>([["a", l]]);
const r: [string, Cursor][] = [...m.entries()];
console.log(r[0][1].column);
