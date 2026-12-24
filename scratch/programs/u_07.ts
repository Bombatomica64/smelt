import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
let i: int32 = 5;
function set(): void { i = 2147483647; }
if (i < 10) { set(); i = i + 1; }
