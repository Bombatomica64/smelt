import type { int32 } from "bun";
class Box<T> { constructor(public v: T) {} set(v: T): void { this.v = v; } }
function id<T>(v: T): T { return v; }
interface R { row: int32 }
const r: R = { row: 5 };
const b = new Box<int32>(4);
b.set(6);
b.v = 7;
const c = new Box<int32>(r.row);
const n = id<int32>(9);
console.log(b.v, c.v, n);
