import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface S { show(p: Loose): number; }
const s: S = { show(p: Loose): number { return p.column / 2; } };
console.log(s.show(c));
