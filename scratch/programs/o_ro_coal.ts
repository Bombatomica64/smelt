import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cs: Cursor[] = [{ column: 1 }];
function f(p?: Cursor): Loose { return p ?? { column: 2.5 }; }
console.log(f().column, f({ column: 4 }).column / 8);
