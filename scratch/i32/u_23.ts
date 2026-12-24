import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const l: Loose = { column: 1.5 };
const c: Cursor = { column: 1 };
Object.assign(c, l);
