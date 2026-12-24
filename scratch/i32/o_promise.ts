import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
async function go(): Promise<void> { const ls = await Promise.all(cs.map(async (x) => ({ column: x.column / 2 }))); console.log(ls[0].column); }
void go();
