import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const r = cs.reduce((acc: Loose[], x) => { acc.push({ column: x.column / 2 }); return acc; }, []);
const q = cs.reduce((acc: Loose[], x) => [...acc, { column: x.column / 4 }], []);
console.log(r.length, r[1].column, q[0].column);
