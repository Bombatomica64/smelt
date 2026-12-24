import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
class Pos { x: int32 = 0; y: int32 = 0; }
function draw(o: { x: number; y: number }): number { return (o.x + o.y) / 2; }
const p = new Pos();
p.x = 3;
console.log(draw(p), draw({ x: 1.5, y: 1 }));
