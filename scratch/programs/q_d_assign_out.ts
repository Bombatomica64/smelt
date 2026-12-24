import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

const c: Cursor = { column: 5 };
const l: Loose = { column: 0.5 };
Object.assign(l, c);
console.log(l.column / 2);
