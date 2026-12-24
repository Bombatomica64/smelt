import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
class Box<T> { items: T[] = []; put(p: T): number { this.items.push(p); return this.items.length; } }
const b = new Box<Cursor>();
console.log(b.put({ column: 3 }), b.items[0].column / 2);
