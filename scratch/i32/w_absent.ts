import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: { column: number } = { column: 0.5 };
function pick(w: Loose | undefined, up: boolean, d?: Cursor | null) { return w || (up ? cursor : d); }
console.log(pick(undefined, true)?.column, pick(undefined, false), pick(undefined, false, null), pick(undefined, false, cursor)?.column, pick(wide, false)?.column);
