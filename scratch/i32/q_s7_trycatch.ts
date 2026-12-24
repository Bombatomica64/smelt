import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

function f(i: int32): number { if (i < 10) { try { i = 2147483647; throw new Error("x"); } catch { i = i + 1; } } return i; }
console.log(f(1));
