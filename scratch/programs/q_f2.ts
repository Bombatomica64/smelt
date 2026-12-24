import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cs: Cursor[] = [{ column: 1 }];
const zs = cs.map((c) => ({ column: c.column / 2, name: "a" }));
console.log(zs[0].column);
