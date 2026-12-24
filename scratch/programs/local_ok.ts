import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function mk(): number { class C { take(n: int32, s: number): number { return n + s; } } return new C().take(1, 1.5); }
console.log(mk());
