import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(p: Cursor | null, q: Cursor | string): number { return (p ? p.column : 0) + (typeof q === "string" ? 0.5 : q.column); } }
const a: Cursor = { column: 3 };
console.log(new C().take(a, "s"), new C().take(null, a));
