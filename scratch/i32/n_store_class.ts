import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
class Store { items: Cursor[] = []; push(c: Cursor): this { this.items.push(c); return this; } mean(): Loose { return { column: this.items.reduce((a, x) => a + x.column, 0) / this.items.length }; } }
console.log(new Store().push(c).push({ column: 2 }).mean().column);
