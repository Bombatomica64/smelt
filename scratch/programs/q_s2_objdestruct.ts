import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

let i: int32 = 0;
const l: Loose = { column: 1.5 };
({ column: i } = l);
console.log(i);
