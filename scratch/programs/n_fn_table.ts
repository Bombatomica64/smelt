import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const ops: Record<string, (x: Cursor) => Loose> = { half: (x) => ({ column: x.column / 2 }), same: (x) => ({ column: x.column }) };
console.log(ops["half"](c).column, cs.map(ops["half"]).length);
