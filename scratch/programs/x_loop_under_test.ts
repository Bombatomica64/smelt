import type { int32 } from "bun";
function f(i: int32): number { let k: int32 = i; if (k < 10) { while (true) { k = k + 1; if (k < 0) break; } } return k; } console.log(f(1));
