import type { int32 } from "bun";
function f(i: int32): number { let k: int32 = i; let j: int32 = 0; if (k < 2147483647) { k = k + 1; j = k + 1; } return j; } console.log(f(2147483646));
