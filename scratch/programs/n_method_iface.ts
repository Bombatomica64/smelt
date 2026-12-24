import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
interface S { add(c: Cursor, by: number): number; }
class A implements S { add(c: Cursor, by: number): number { return c.column + by; } }
const s: S = new A();
console.log(s.add(c, 0.5));
