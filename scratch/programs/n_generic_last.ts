import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
function last<T>(xs: T[]): T { return xs[xs.length - 1]; }
console.log(last(cs).column / 4, last(ls).column);
