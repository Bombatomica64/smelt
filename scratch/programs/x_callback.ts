import type { int32 } from "bun";
function run(f: (a: int32) => number): number { return f(1.5); } console.log(run((a: int32) => a));
