import type { int32 } from "bun";
function f(a: int32): number { const k: int32 = a >>> 0; return k; } console.log(f(-1));
