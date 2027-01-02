// A function read from a field is the one the field holds when it is read, whatever a
// later operand puts there: passed on, stored, and called.
type Say = () => string;
interface Box { cb: Say; n: number }
const box: Box = { cb: () => "before", n: 1 };
function swap(): number { box.cb = () => "after"; return 1; }
function reset(): void { box.cb = () => "before"; }
function show(f: Say, n: number): string { return f() + n; }
function pick(n: number, f: Say, m: number): string { return n + f() + m; }
// passed
console.log(show(box.cb, swap())); reset();
console.log(pick(swap(), box.cb, 1)); reset();
console.log(pick(0, box.cb, swap()), box.cb()); reset();
// stored: a tuple, a list, a record, a nested literal
const pair: [Say, number] = [box.cb, swap()]; reset();
const list: Say[] = [box.cb, (swap(), box.cb)]; reset();
const held: Box = { cb: box.cb, n: swap() }; reset();
const nested: { inner: { cb: Say }; n: number } = { inner: { cb: box.cb }, n: swap() }; reset();
held.n++;
console.log(pair[0](), list.map((f) => f()).join(), held.cb(), held.n, nested.inner.cb());
// called: the callee is read before its arguments
class Caller {
  tag = "caller";
  cb: (n: number) => string = (n) => "before" + n;
  log: string[] = [];
  swap(): number { this.cb = (n) => "after" + n; return 1; }
  reset(): void { this.cb = (n) => "before" + n; }
  call(): string { return this.cb(this.swap()); }
  nested(): string { return this.cb(this.cb(this.swap()).length); }
  passed(): string { return this.take(this.cb, this.swap()); }
  take(f: (n: number) => string, n: number): string { return f(n) + this.tag; }
  each(xs: number[]): string { return xs.map(this.cb).join() + [this.cb, this.swap()].length; }
}
const caller = new Caller();
console.log(caller.call()); caller.reset();
console.log(caller.nested()); caller.reset();
console.log(caller.passed()); caller.reset();
console.log(caller.each([1, 2]), caller.cb(3)); caller.reset();
console.log(caller.cb(caller.swap()), caller.cb(0)); caller.reset();
// a method of an object that names `this` keeps it
interface Counter { n: number; up: (by: number) => number }
function counter(): Counter {
  const made: Counter = { n: 0, up(by: number): number { this.n += by; return this.n; } };
  return made;
}
const count = counter();
const other = counter();
function trade(): number { count.up = () => -1; return 5; }
console.log(count.up(trade()), count.n, count.up(1), other.up(2), other.n);
// an element of a list, an entry of a record
const fs: ((n: number) => string)[] = [(n) => "first" + n];
function swapFirst(): number { fs[0] = (n) => "second" + n; return 2; }
console.log(fs[0](swapFirst()), fs[0](0));
const table: Record<string, (n: number) => string> = { go: (n) => "go" + n };
function swapGo(): number { table.go = (n) => "gone" + n; return 3; }
console.log(table.go(swapGo()), table["go"](0));
// optional functions
interface Maybe { cb?: (n: number) => string }
const maybe: Maybe = { cb: (n) => "set" + n };
function unset(): number { maybe.cb = undefined; return 4; }
console.log(maybe.cb?.(unset()), maybe.cb?.(0));
maybe.cb = (n) => "again" + n;
console.log(maybe.cb!(unset()), maybe.cb === undefined);
// compared, and chosen
const eq = (): boolean => { const was = box.cb; return was === box.cb && box.cb !== (swap(), box.cb); };
console.log(eq()); reset();
const chosen = (box.n > 0 ? box.cb : () => "none"); swap(); console.log(chosen()); reset();
// functions that take callbacks and are replaced while they are called
interface Walk { each: (xs: number[], f: (x: number) => number) => number[] }
const walk: Walk = { each: (xs, f) => xs.map(f) };
function items(): number[] { walk.each = () => []; return [1, 2]; }
console.log(walk.each(items(), (x) => x * 2).join(), walk.each([1], (x) => x).length);
// a function that throws in the argument leaves the callee alone
function fails(): number { box.cb = () => "thrown"; throw new Error("no"); }
try { show(box.cb, fails()); } catch { console.log(box.cb()); }
// async
async function later(): Promise<number> { await null; return swap(); }
reset();
async function main(): Promise<void> { console.log(show(box.cb, await later())); reset(); const t: [Say, number] = [box.cb, await later()]; console.log(t[0]()); }
await main();
