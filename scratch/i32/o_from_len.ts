import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const xs: Cursor[] = Array.from({ length: 2 }, (_, i) => ({ column: i | 0 }));
console.log(xs[1].column / 2);
