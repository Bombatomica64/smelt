import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const by = new Map<number, Cursor[]>();
for (const x of cs) { const k = x.column % 2; const g = by.get(k) ?? []; g.push(x); by.set(k, g); }
console.log(by.get(1)!.length, by.size);
