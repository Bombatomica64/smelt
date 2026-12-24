import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const r: Record<string, Cursor> = { a: { column: 1.5 } };
