import type { int32 } from "bun";
interface P { x?: int32; }
let i: int32 = 0;
do { i = i + 1; } while (i < 5);
console.log(i);
