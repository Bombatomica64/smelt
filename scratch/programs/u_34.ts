import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface A { get(): int32; }
const a: A = { get(): number { return 1.5; } };
