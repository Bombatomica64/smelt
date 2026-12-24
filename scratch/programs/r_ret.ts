import type { int32 } from "bun";
interface P { x?: int32; }
function f(n: int32): int32 { if (n >= 100) return 0; return n + 1; }
console.log(f(3));
