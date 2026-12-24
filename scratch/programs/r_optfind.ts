import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class C { take(p?: Cursor): number { return p ? p.column / 2 : 0; } }
const cs: Cursor[] = [{ column: 3 }];
console.log(new C().take(cs.find((x) => x.column > 2)), new C().take(), new C().take({ column: 5 }));
