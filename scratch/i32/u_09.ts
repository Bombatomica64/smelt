import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const xs: Cursor[] = [];
xs.push({ column: 1.5 });
