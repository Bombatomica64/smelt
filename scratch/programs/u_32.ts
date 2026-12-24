import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class A { v(x: number): number { return x; } }
class B extends A { v(x: int32): number { return x; } }
