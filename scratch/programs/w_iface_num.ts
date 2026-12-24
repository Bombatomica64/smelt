import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface I { get(): number; }
class A implements I { get(): int32 { return 3; } }
const i: I = new A();
console.log(i.get() / 2);
