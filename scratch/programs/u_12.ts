import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const m = new Map<string, Cursor>();
m.set("a", { column: 1.5 });
