import type { int32 } from "bun";
function f(n: int32): number { let s: int32 = 0; for (let i: int32 = 0; i <= n; i++) { s = i; } return s; } console.log(f(3));
