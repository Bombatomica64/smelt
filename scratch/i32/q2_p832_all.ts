import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const l: Loose = { ...c };
l.column = 1.5;
console.log("c", l.column, c.column);
class Pos { x: int32 = 0; y: int32 = 0; }
function draw(o: { x: number; y: number }): number { return (o.x + o.y) / 2; }
const p = new Pos(); p.x = 3;
console.log("h", draw(p), draw({ x: 1.5, y: 1 }));
function put(o: { x: number; y: number }): void { o.x = 1.5; }
put(p);
console.log("h2", p.x);
