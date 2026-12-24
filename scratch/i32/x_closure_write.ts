import type { int32 } from "bun";
function f(i: int32): number { let k: int32 = i; const up = (): void => { k = 2147483647; }; if (k < 10) { up(); k = k + 1; } return k; } console.log(f(1));
