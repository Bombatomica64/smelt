import type { int32 } from "bun";
function g(a: int32, b: int32): number { return a + b; } const xs: [number, number] = [1.5, 2]; console.log(g(...xs));
