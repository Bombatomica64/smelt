import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: { column: number } = { column: 0.5 };
function pick(w: { column: number } | undefined, up: boolean) { return w ?? (up ? cursor : 7); }
const r = pick(undefined, true), s = pick(undefined, false);
console.log(typeof r === "number" ? r : r.column, typeof s === "number" ? s : s.column);
