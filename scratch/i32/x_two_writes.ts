import type { int32 } from "bun";
function f(i: int32): number { let k: int32 = i; if (k < 2147483647) { k = k + 1; k = k + 1; } return k; } console.log(f(2147483646));
