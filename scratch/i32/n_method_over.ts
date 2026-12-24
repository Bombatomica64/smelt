import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
class S { add(c: Cursor, by: number): number { return c.column + by; } }
class A extends S { add(c: Cursor, by: number): number { return super.add(c, by) * 2; } }
const xs: S[] = [new S(), new A()];
console.log(xs.map((s) => s.add(c, 0.5)).join());
