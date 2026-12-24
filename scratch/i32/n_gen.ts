import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
function* walk(): Generator<Cursor> { for (const x of cs) { yield x; } yield { column: 9 }; }
const out: Loose[] = [];
for (const x of walk()) { out.push({ column: x.column / 2 }); }
console.log(out.map((o) => o.column).join());
