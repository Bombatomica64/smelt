import type { int32 } from "bun";
function f(n: int32): number { let i: int32 = 0; let j: int32 = 0; while (i < 2147483647) { i = 2147483647; j = i + 1; } return j; } console.log(f(3));
