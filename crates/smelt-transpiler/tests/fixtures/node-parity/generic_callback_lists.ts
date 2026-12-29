// A list of callbacks crosses a generic call as itself: what either side does to it, the other sees.
function addTo<T>(fns: ((x: T) => T)[], fn: (x: T) => T): number { fns.push(fn); return fns.length; }
const ns: ((x: number) => number)[] = [(x) => x + 1];
console.log(addTo(ns, (x) => x * 2), ns.length, ns.map((f) => f(5)));
function runAll<T>(fns: ((x: T) => T)[], x: T): T { let v = x; for (let i = 0; i < fns.length; i++) v = fns[i](v); return v; }
const grow: ((x: number) => number)[] = [];
grow.push((x) => { if (grow.length < 3) grow.push((y) => y + 10); return x + 1; });
console.log(runAll(grow, 0), grow.length);
function drop<T>(fns: ((x: T) => T)[]): void { fns.length = 0; }
drop(ns);
console.log(ns.length);
function swap<T>(fns: ((x: T) => T)[], fn: (x: T) => T): void { fns[0] = fn; }
swap(grow, (x) => x - 1);
console.log(grow[0](1));
interface Hooks<T> { before?: (x: T) => T; }
function setHook<T>(h: Hooks<T>, fn: (x: T) => T): void { h.before = fn; }
const h: Hooks<number> = {};
setHook(h, (x) => x * 3);
console.log(h.before?.(4));
class Bus<S> { constructor(s: S) {} on<T>(fns: ((x: T) => T)[], fn: (x: T) => T): number { fns.push(fn); return fns.length; } }
const kept: ((x: string) => string)[] = [];
console.log(new Bus(1).on(kept, (s) => s + "!"), kept.length, kept.map((f) => f("a")));
function keep<T>(fns: ((x: T) => T)[]): { all: ((x: T) => T)[] } { return { all: fns }; }
const box = keep(kept);
box.all.push((s) => s + "?");
console.log(kept.length, box.all === kept);
