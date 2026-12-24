import type { int32 } from "bun";
function f(i: int32): number { let k: int32 = i; if (k < 10 && (k = 2147483647) > 0) { k = k + 1; } return k; } console.log(f(1));
