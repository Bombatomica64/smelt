// An int32 property seen as a `number`: a value it does not have is not cut.
import type { int32 } from "bun";
class Pos { x: int32 = 0; }
interface Loose { x: number }
interface Cell<T> { x: T }
interface Holder { item: Loose }
function put(o: { x: number }): void { o.x = 1.5; }
function named(o: Loose, next: number): void { o.x = next; }
function give<T>(o: { x: T }, next: T): void { o.x = next; }
function given<T>(o: Cell<T>, next: T): void { o.x = next; }
function back(p: Pos): Loose { return p; }
function read(p: Pos): number { return p.x; }
function own(p: Pos): string {
  try { return String(read(p)); } catch (e) { return `${e instanceof TypeError} ${(e as Error).message}`; }
}

// An argument: a named type, one written in place, and both generic.
const a = new Pos();
named(a, 7); console.log(own(a), JSON.stringify(a));
named(a, 1.5); console.log(own(a), JSON.stringify(a));
a.x = 3; console.log(own(a), JSON.stringify(a));
const b = new Pos(); put(b); console.log(own(b), JSON.stringify(b));
const c = new Pos(); give(c, 2.5); console.log(own(c), JSON.stringify(c));
const d = new Pos(); given(d, 3.5); console.log(own(d), JSON.stringify(d));
given(d, 9); console.log(own(d));

// A variable, a property, a result and a list's item.
const e = new Pos(); const l: Loose = e; l.x = 4.5; console.log(own(e), l.x);
l.x = -0; console.log(own(e), Object.is(l.x, -0));
const f = new Pos(); const h: Holder = { item: f }; h.item.x = 5.5; console.log(own(f), h.item.x);
const g = new Pos(); back(g).x = 6.5; console.log(own(g));
const i = new Pos(); const all: Loose[] = [i]; all[0].x = 8.5; console.log(own(i), all[0].x);
all[0].x = 2 ** 31; console.log(own(i));
