// Such functions in slots of a class: wrapped, absent, async, on a subclass.
class Box {
  constructor(public n: number) {}
  slot?: (this: Box, by: number) => number;
  grow(by: number): number { return this.slot ? this.slot(by) : -1; }
  through(by: number): number { return step.call(this, by); }
}
const step = function (this: Box, by: number): number { this.n += by; return this.n; };
const box = new Box(1);
console.log(box.grow(1), box.slot?.(1), box.through(5), box.n);
box.slot = step;
console.log(box.grow(2), box.slot?.(3), box.slot.call(new Box(100), 1), box.n);
const taps: string[] = [];
function traced<T extends { n: number }, A extends unknown[], R>(name: string, f: (this: T, ...args: A) => R): (this: T, ...args: A) => R {
  let calls = 0;
  return function (this: T, ...args: A): R { calls += 1; taps.push(`${name}${calls}@${this.n}`); return f.call(this, ...args); };
}
box.slot = traced("s", step);
box.grow(1); box.slot(1); box.slot.apply(box, [2]);
console.log(taps.join(), box.n);
const later = async function (this: Box, by: number): Promise<number> { await null; this.n += by; return this.n; };
later.call(box, 10).then((v) => console.log(v, box.n));
const boom = function (this: Box): never { throw new Error(`boom ${this.n}`); };
try { boom.call(box); } catch (e) { console.log((e as Error).message); }
class Sub extends Box { extra = "x"; }
const sub = new Sub(40);
const who = function (this: Box): boolean { return this instanceof Sub; };
const loose: any = who;
console.log(who.call(sub), who.call(box), loose.call(sub), loose.call(box), step.call(sub, 2), sub.n);
const same = function (this: Box): Box { return this; };
const eraser: any = same;
console.log(eraser.call(sub) === sub, same.call(sub) === sub);
[1, 2].forEach(function (this: void, x) { taps.push(String(x)); });
console.log(taps.length);
export {};
