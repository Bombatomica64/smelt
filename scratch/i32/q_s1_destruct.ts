import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

let i: int32 = 0;
[i] = [1.5];
console.log(i);
