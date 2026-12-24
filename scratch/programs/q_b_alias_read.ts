import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

const c: Cursor = { column: 5 };
const l: Loose = c;
console.log(l.column / 2);
