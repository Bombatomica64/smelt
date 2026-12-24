import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 1 };
const k: keyof Cursor = "column";
c[k] = 1.5;
