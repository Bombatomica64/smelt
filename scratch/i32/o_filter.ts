import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
console.log(cs.filter((c) => c.column > 1.5).length, cs.filter((c) => c.column > 1)[0].column);
