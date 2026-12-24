import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
class A { column: int32 = 3; twice(): number { return this.column * 2; } }
const a = new A();
function f(p: Loose): void { p.column = 7; }
f(a);
console.log(a.twice(), a.column);
