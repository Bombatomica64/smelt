import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: Loose = { column: 0.5 };
function either(up: boolean, w: Loose) { return (up && cursor) || w; }
function text(up: boolean, w: Loose): Loose { return (up && cursor) || w; }
function given(up: boolean, c: Cursor | undefined, w: Loose) { return (up && c) || w; }
function absent(up: boolean, w?: Loose) { return (up && cursor) || w; }
function words(up: boolean) { return (up && cursor) || "text"; }
console.log(either(true, wide).column, either(false, wide).column);
console.log(text(true, wide).column, text(false, wide).column);
console.log(given(true, cursor, wide).column, given(true, undefined, wide).column, given(false, cursor, wide).column);
console.log(absent(true)?.column, absent(false), absent(false, wide)?.column);
const a = words(true), b = words(false);
console.log(typeof a === "string" ? a : a.column, typeof b === "string" ? b : b.column);
