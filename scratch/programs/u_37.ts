import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface Wide extends Cursor { column: number; }
const w: Wide = { column: 1.5 };
