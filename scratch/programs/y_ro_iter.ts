import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const l: Loose = { column: 1.5 };
const ls: Loose[] = [l, { column: 2.5 }];
function f(ps: Loose[]): void { const [a, ...r] = ps; r[0].column = 1.5; }
f(cs);
console.log(cs[1].column);
