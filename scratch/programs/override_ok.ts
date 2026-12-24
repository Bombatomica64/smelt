import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class B { take(n: int32, s: number): number { return n + s; } }
class C extends B { take(n: int32, s: number): number { return n * s; } }
const cs: B[] = [new B(), new C()];
for (const c of cs) { console.log(c.take(1, 1.5)); }
