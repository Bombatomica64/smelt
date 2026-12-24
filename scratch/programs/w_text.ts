import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: { column: number } = { column: 0.5 };
function pick(w: { column: number } | undefined, up: boolean) { return w || (up ? cursor : "text"); }
const r = pick(undefined, false), s = pick(undefined, true), t = pick(wide, false);
console.log(typeof r === "string" ? r : r.column, typeof s === "string" ? s : s.column, typeof t === "string" ? t : t.column);
