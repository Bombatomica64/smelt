import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
async function f(): Promise<Cursor> { return { column: 1.5 }; }
