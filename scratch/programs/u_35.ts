import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface A { get(): int32; }
function h(): number { return 1.5; }
const a: A = { get: h };
