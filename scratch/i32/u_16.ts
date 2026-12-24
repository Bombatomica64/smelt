import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const t: [Cursor, number] = [{ column: 1.5 }, 2];
