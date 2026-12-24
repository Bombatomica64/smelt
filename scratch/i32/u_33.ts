import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface A { set(n: int32): number; }
const a: A = { set(n: number): number { return n; } };
