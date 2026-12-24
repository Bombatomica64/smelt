import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { async take(n: int32, s: number): Promise<number> { return n + s; } }
void new C().take(1.5, 1).then((v) => { console.log(v); });
