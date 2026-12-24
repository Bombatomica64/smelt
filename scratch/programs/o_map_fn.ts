import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
function half(c: Cursor): Loose { return { column: c.column / 2 }; }
console.log(cs.map(half)[0].column, cs.flatMap((c) => [half(c)]).length);
