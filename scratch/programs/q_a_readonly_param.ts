import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

function show(p: Loose): string { return "at " + p.column / 2; }
const c: Cursor = { column: 5 };
console.log(show(c));
