import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface I { take(p: Cursor): number; }
class A implements I { take(p: Loose): number { return p.column / 2; } }
const i: I = new A();
console.log(i.take(c));
