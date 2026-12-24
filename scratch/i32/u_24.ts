import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cs: Cursor[] = [1.5].map((x) => ({ column: x }));
