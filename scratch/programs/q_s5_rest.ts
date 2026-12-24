import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

function f(...ns: number[]): number { return g(ns[0]); }
function g(n: int32): number { return n; }
console.log(f(1.5));
