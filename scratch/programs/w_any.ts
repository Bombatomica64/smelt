import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: { column: number } = { column: 0.5 };
function pick(w: { column: number } | undefined, up: boolean, o: any) { return w || (up ? cursor : o.n); }
const o: any = { n: 3 };
console.log(pick(undefined, false, o), pick(undefined, true, o).column, pick(wide, true, o).column);
