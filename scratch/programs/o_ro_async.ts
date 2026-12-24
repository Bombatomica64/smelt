import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
async function f(p: Loose): Promise<number> { return p.column / 2; }
void f(c).then((n) => { console.log(n); });
