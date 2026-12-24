import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
interface Tag<T> { v: T; n: int32; }
class C { take(p: Tag<string>): number { return p.n / 2; } }
const t: Tag<string> = { v: "a", n: 3 };
console.log(new C().take(t), new C().take({ v: "b", n: 5 }));
