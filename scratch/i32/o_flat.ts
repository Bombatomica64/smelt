import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const n: Cursor[][] = [cs, [c]];
console.log(n.flat().length, n.flat()[2].column / 2);
