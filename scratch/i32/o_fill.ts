import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const xs: Cursor[] = new Array<Cursor>(2).fill({ column: 3 });
console.log(xs[1].column / 2);
