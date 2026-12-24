import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const s = new Set<Cursor>();
s.add({ column: 1.5 });
