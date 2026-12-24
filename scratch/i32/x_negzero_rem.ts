import type { int32 } from "bun";
function f(a: int32): number { const k: int32 = -(a & 7) % 3; return 1 / k; } console.log(f(3));
