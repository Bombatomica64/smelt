import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { #take(n: int32, s: number): number { return n + s; } go(): number { return this.#take(1, 1.5); } }
console.log(new C().go());
