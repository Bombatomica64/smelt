import type { int32 } from "bun";
class Pos { x: int32 = 3; }
interface Loose { x: number; }
function f(up: boolean, p: Pos): Loose { return up ? p : { x: 1.5 }; }
function g(up: boolean, p: Pos): Loose { return up ? { x: 1.5 } : p; }
function h(p: Pos | undefined): Loose { return p ?? { x: 2.5 }; }
const p = new Pos();
console.log(f(true, p).x, f(false, p).x, g(true, p).x, g(false, p).x, h(p).x, h(undefined).x);
f(true, p).x = 8; console.log(p.x); h(p).x = 9; console.log(p.x); g(false, p).x = 10; console.log(p.x);
