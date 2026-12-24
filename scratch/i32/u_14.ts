import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface Doc { cursor: Cursor; }
const d: Doc = { cursor: { column: 1.5 } };
