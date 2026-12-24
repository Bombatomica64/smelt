import type { int32 } from "bun";
function f(i: int32, b: boolean): number { let k: int32 = i; if (!(k >= 10 && b)) { k = k + 1; } return k; } console.log(f(2147483647, false));
