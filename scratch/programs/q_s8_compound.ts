import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

class C { n: int32 = 0; } 
const c = new C(); c.n += 1.5; console.log(c.n);
