import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
abstract class S { abstract add(c: Cursor, by: number): number; twice(c: Cursor): number { return this.add(c, 0.25) * 2; } }
class A extends S { add(c: Cursor, by: number): number { return c.column + by; } }
const s: S = new A();
console.log(s.add(c, 0.5), s.twice(c));
