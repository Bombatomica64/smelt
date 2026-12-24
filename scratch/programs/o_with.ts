import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
console.log(cs.with(0, { column: 9 })[0].column / 2, cs.toReversed()[0].column / 4);
