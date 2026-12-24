import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const k = [1].length;
const c: Cursor = k > 1 ? { column: 1 } : { column: 1.5 };
