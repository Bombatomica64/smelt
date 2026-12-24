import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const z = cs.map((x, i) => ({ a: x, b: ls[i] }));
console.log(z[0].a.column / 2, z[1].b.column);
const t = cs.map((x, i): [Cursor, Loose] => [x, ls[i]]);
for (const [a, b] of t) { console.log(a.column + b.column); }
