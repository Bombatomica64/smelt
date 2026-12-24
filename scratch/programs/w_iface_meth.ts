import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface I { get(): Loose; }
class A { get(): Cursor { return c; } }
const i: I = new A();
console.log(i.get().column / 2);
