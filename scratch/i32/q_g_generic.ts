import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

function first<T extends Loose>(xs: T[]): number { return xs[0].column / 2; }
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
cs.sort((a, b) => b.column - a.column);
console.log(first(cs), JSON.stringify(cs), cs.filter((c) => c.column > 1).length);
