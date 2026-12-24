import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class A { v(): int32 { return 1; } }
class B extends A { v(): number { return 1.5; } }
