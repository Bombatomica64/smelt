import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: { column: number } = { column: 0.5 };
function pick(w: Loose | undefined, up: boolean) { return w || (up ? cursor : { column: 1.5 }); }
console.log(pick(undefined, true).column, pick(undefined, false).column, pick(wide, true).column);
