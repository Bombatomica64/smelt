// A spread argument is a new array: the callee writes or keeps its own rest list.
function grow(...xs: number[]): number { xs.push(9); return xs.length; }
function keep<T>(...xs: T[]): T[] { return xs; }
function shrink<T>(...xs: T[]): number { xs.pop(); return xs.length; }
function viaT<T>(xs: T[]): number { shrink(...xs); return xs.length; }
class Box { all: number[] = []; add(...xs: number[]): void { this.all = xs; } }
const a = [1, 2];
console.log(grow(...a), a, keep(...a) === a, viaT(a), a);
const b = new Box(); b.add(...a); b.all.push(5); console.log(a, b.all);
const held = { grow }; console.log(held.grow(...a), a);
const local = (...xs: number[]) => { xs[0] = 100; return xs.length; }; local(...a); console.log(a);
type Count = (...xs: number[]) => number;
const wipe: Count = (...xs) => { xs.push(7); return xs.length; };
function pass(f: Count, xs: number[]): number { return f(...xs); }
console.log(pass(wipe, a), a);
const inner = (...xs: number[]) => wipe(...xs) + xs.length;
console.log(inner(...a), a);
console.log(((...xs: number[]) => { xs.reverse(); return xs; })(...a), a);
console.log(wipe.apply(null, a), a, wipe.call(null, ...a), a);
class Bag { items: number[]; constructor(...xs: number[]) { this.items = xs; } }
const bag = new Bag(...a);
bag.items.push(6);
console.log(bag.items, a);
function late(cb: () => void, ...xs: number[]): number { cb(); return xs.length; }
console.log(late(() => { a.push(3); }, ...a), a);
async function wait(...xs: number[]): Promise<number> { await null; xs.push(1); return xs.length; }
function* each(...xs: number[]): Generator<number> { for (const x of xs) yield x; xs.push(0); }
const waiting = wait(...a);
a.push(4);
const steps = each(...a);
a.push(5);
console.log([...steps], a);
waiting.then((n) => console.log(n, a));
