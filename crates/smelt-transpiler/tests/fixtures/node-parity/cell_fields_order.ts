// The object a write goes to is chosen before its value is computed, and the value may
// change the variable, the field or the list the object was read from.
class Counter {
  n: number = 0;
  on: boolean = false;
  name: string;
  next: Counter | null = null;
  constructor(name: string) { this.name = name; }
  bump(): number { this.n++; return this.n; }
}
let cur = new Counter("a");
const first = cur;
function swap(name: string, out: number): number { cur = new Counter(name); return out; }
cur.n = swap("b", 5);
console.log(first.n, cur.n, cur.name);
const second = cur;
cur.n = [1, 2, 3].reduce((sum, one) => { cur = new Counter("c" + one); return sum + one; }, 0);
console.log(second.n, cur.n, cur.name);
const third = cur;
cur.n += swap("d", 7);
console.log(third.n, cur.n, cur.name);
// through a captured variable
function captured(): void {
  let held = new Counter("x");
  const was = held;
  const change = (): number => { held = new Counter("y"); return 9; };
  held.n = change() + 1;
  console.log(was.n, held.n, held.name);
  held.on = [1].some(() => { held = new Counter("z"); return true; });
  console.log(held.on, held.name);
}
captured();
// through a field of another object
class Box { inner: Counter; count = 0; constructor(c: Counter) { this.inner = c; }
  turn(): number { const old = this.inner; this.inner = new Counter("turned"); return old.n + 1; }
  run(): void { const old = this.inner; this.inner.n = this.turn(); console.log(old.n, this.inner.n, this.inner.name); }
  sum(xs: number[]): void { this.count = xs.reduce((s, x) => { this.count++; return s + x + this.count; }, 0); console.log(this.count); } }
const box = new Box(new Counter("box"));
box.run();
box.sum([1, 2, 3]);
// through a list that grows while the value is computed
const list = [new Counter("l0")];
const l0 = list[0];
list[0].n = [1, 2].map((x) => { list.unshift(new Counter("new" + x)); return x; }).length;
console.log(l0.n, list.map((one) => one.n).join());
// a literal: fields that copy and fields that do not, in the order written
interface Made { label: string; at: number; tail: string; last: number }
let tick = 0;
const step = (): number => ++tick;
const made: Made = { label: "s" + step(), at: step(), tail: "t" + step(), last: step() };
made.at = made.at + step();
console.log(made.label, made.at, made.tail, made.last);
let text = "abc";
const grow = (): string => { text += "d"; return text; };
const lit: Made = { label: grow(), at: text.length, tail: grow(), last: text.length };
lit.last++;
console.log(lit.label, lit.at, lit.tail, lit.last);
// a missing link throws before or after the value, as in Node
const lone = new Counter("lone");
try { lone.next!.n = step(); } catch (e) { console.log(e instanceof TypeError, tick); }
// a literal whose fields read an untyped object: its getters run in the order written
const told: any = {
  get label() { console.log("label"); return "l"; },
  get at() { console.log("at"); return 1; },
  get tail() { console.log("tail"); return "t"; },
  get last() { console.log("last"); return 2; },
};
function read(from: any): Made {
  const read: Made = { label: from.label, at: from.at, tail: from.tail, last: from.last };
  read.at++;
  return read;
}
console.log(JSON.stringify(read(told)));
function failed(from: any): string {
  try { return read(from).label; } catch { return "thrown"; }
}
console.log(failed({ get label() { console.log("first"); return "l"; }, get at() { throw new Error("at"); }, get tail() { console.log("never"); return "t"; } }));
