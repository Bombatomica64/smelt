import type { int32 } from "bun";
interface P { x?: int32; }
function f(n: int32): int32 { return n > 0 ? -n : 0; }
console.log(f(3));
