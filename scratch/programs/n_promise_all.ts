import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
async function get(n: int32): Promise<Cursor> { return { column: n }; }
async function go(): Promise<void> { const r = await Promise.all([get(1), get(2)]); const l: Loose = { column: r[1].column / 4 }; console.log(r[0].column, l.column); }
void go();
