// The same for a value, with interfaces declared below their use.
function first(): number { return value + 1; }
try { console.log(first()); } catch (e) { console.log(e instanceof ReferenceError, (e as Error).message); }
const value = Math.max(3, 4);
console.log(first());
function area(b: Shape): number { b.w += 1; return b.w * b.h; }
interface Shape extends Base { h: number }
interface Base { w: number }
console.log(area({ w: 1, h: 3 }));
type Point = { x: number };
const move = (p: Point, by: Delta): void => { p.x += by.d; p.x++; };
interface Delta { d: number }
function go(): void { const p: Point = { x: 1 }; move(p, { d: 2 }); console.log(p.x); }
go();
export {};
