import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const x = cs.pop();
console.log(x ? x.column / 4 : 0, cs.shift()!.column / 2);
