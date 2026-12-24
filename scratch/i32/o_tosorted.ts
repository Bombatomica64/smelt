import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
console.log([...cs].sort((a, b) => b.column - a.column)[0].column / 4, cs[0].column);
