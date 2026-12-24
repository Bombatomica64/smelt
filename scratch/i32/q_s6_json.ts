import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

const c = JSON.parse('{"column":7}') as Cursor;
console.log(c.column / 2);
