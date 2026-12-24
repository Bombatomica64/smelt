import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function f(l: Loose): void { l.column = 1.5; }
const c: Cursor = { column: 1 };
f(c);
