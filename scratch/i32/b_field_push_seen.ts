import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
class H { items: Loose[]; constructor(items: Loose[]) { this.items = items; } add(p: Loose): number { this.items.push(p); return this.items.length; } }
const h = new H(cs);
h.add({ column: 1.5 });
console.log(cs.length);
