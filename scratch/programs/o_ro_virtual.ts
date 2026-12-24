import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
class V { show(p: Loose): number { return p.column / 2; } }
class W extends V { show(p: Loose): number { return p.column / 4; } }
const vs: V[] = [new V(), new W()];
for (const v of vs) { console.log(v.show(c)); }
