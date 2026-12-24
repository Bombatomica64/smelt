import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { *take(n: int32, s: number): Generator<number> { yield n + s; } }
for (const v of new C().take(1.5, 1)) { console.log(v); }
