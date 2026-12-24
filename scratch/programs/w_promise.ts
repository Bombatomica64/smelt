import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
async function f(p: Promise<Loose>): Promise<void> { const v = await p; v.column = 7; }
async function get(): Promise<Cursor> { return c; }
void f(get()).then(() => { console.log(c.column / 2); });
