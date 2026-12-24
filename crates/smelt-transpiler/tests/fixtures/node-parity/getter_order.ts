// Operands around a read that runs a getter: each has the value it had at its own
// place in the source.
export {};
let reads = 0;
const level = { get value(): number { reads += 1; return reads * 10; } };
class Gauge {
  seen = 0;
  get next(): number { this.seen += 1; reads += 100; return this.seen; }
  static count = 0;
  static get made(): number { Gauge.count += 1; return Gauge.count; }
}
const gauge = new Gauge();
function show(...xs: number[]): string { return xs.join(","); }
function three(a: number, b: number, c: number): string { return `${a}|${b}|${c}`; }
console.log("console", reads, level.value, reads);
console.log("typed", three(reads, level.value, reads), three(level.value, reads, level.value));
console.log("rest", show(level.value, reads), show(reads, level.value, reads));
console.log("binary", reads + level.value, level.value + reads, reads - level.value * reads);
console.log("compare", reads < level.value, level.value === reads * 10);
console.log("template", `${reads} ${level.value} ${reads}`);
console.log("list", [level.value, reads], [reads, level.value]);
console.log("object", { a: level.value, b: reads }, { a: reads, b: level.value });
console.log("class", gauge.next, gauge.seen, reads, gauge.next, gauge.seen);
console.log("static", Gauge.made, Gauge.count, Gauge.made, Gauge.count);
console.log("concat", "x" + level.value + reads);
const pair: [number, number] = [level.value, reads];
console.log("tuple", pair);
function local(): string {
  let n = 0;
  const box = { get v(): number { n += 1; return n; } };
  const a = [n, box.v, n];
  const b = { x: n, y: box.v, z: n };
  return `${a.join()} ${b.x}${b.y}${b.z} ${box.v}${n} ${three(n, box.v, n)} ${n + box.v + n}`;
}
console.log("local", local());
class Point { constructor(public x: number, public y: number) {} }
const point = new Point(level.value, reads);
console.log("new", point.x, point.y);
console.log("math", Math.max(level.value, reads), Math.min(reads, level.value));
console.log("ternary", reads > 0 ? level.value : 0, reads, level.value > 0 && reads);
const items = [1, 2, 3];
console.log("method", items.indexOf(level.value, reads), items.slice(reads - reads, level.value).length, reads);
class Meter {
  seen = 0;
  marks: number[] = [];
  get next(): number { this.seen += 1; this.marks.push(this.seen); return this.seen; }
  get ready(): boolean { this.seen += 10; return this.seen > 20; }
}
class Fancy extends Meter { extra = 5; }
function inherited(m: Fancy): string {
  return three(m.seen, m.next, m.seen) + " " + three(m.next, m.extra, m.next);
}
function optional(m?: Meter): string { return `${m?.seen} ${m?.next} ${m?.seen}`; }
function lists(m: Meter): string {
  const marks = m.marks;
  return `${m.next} ${marks.length} ${m.next} ${marks.join("+")} ${m.marks.length}`;
}
function logic(m: Meter, on: boolean): string {
  const left = on && m.ready;
  const right = on || m.ready;
  return `${left} ${right} ${m.seen}`;
}
class Twice {
  inner = new Meter();
  calls = 0;
  get meter(): Meter { this.calls += 1; return this.inner; }
  sum(): number { return this.calls + this.meter.next + this.calls + this.inner.seen; }
  pair(): [number, number, number] { return [this.calls, this.meter.next, this.calls]; }
}
const xs = [10, 20, 30, 40, 50, 60];
function assigned(m: Meter): string {
  const box = { at: 0, v: 0 };
  xs[m.next] = m.seen;
  box.v = m.next + m.seen * m.next;
  return `${xs.join()} ${box.v}`;
}
let ups = 0;
class Global { get up(): number { ups += 1; return ups; } }
const global = new Global();
function onGlobal(): string { return `${ups} ${global.up} ${ups} ${[global.up, ups, global.up].join()}`; }
console.log(inherited(new Fancy()));
console.log(optional(new Meter()), optional());
console.log(lists(new Meter()), logic(new Meter(), false), logic(new Meter(), true));
const twice = new Twice();
console.log(twice.sum(), twice.pair(), twice.meter.next + twice.calls);
console.log(assigned(new Meter()), onGlobal());
const m = new Meter();
console.log(m.next, m.seen, m.next, m.seen, new Map([[m.next, m.seen]]), m.next < m.seen, Math.max(m.next, m.seen));

// A getter reached through an interface, from a class or from an object literal.
interface HasNext { readonly next: number; }
function viaInterface(source: HasNext, owner: Meter): string {
  return three(owner.seen, source.next, owner.seen) + " " + three(source.next, owner.seen, source.next);
}
function viaLiteral(): string {
  let n = 0;
  const source: HasNext = { get next(): number { n += 1; return n; } };
  return `${three(n, source.next, n)} ${n + source.next + n} ${[source.next, n].join()}`;
}
const owner = new Meter();
console.log(viaInterface(owner, owner), viaLiteral());

// An interface whose property only a class computes.
interface Steps { readonly step: number; }
class Walker { taken = 0; get step(): number { this.taken += 1; ups += 1; return this.taken; } }
function onlyClass(source: Steps, walker: Walker): string {
  const around = three(walker.taken, source.step, walker.taken);
  return `${around} ${ups + source.step + ups} ${[ups, source.step, ups].join()}`;
}
const walker = new Walker();
console.log(onlyClass(walker, walker));

// Two getters side by side need no copy of either.
class Box {
  constructor(private side: number) {}
  get width(): number { return this.side; }
  get height(): number { return this.side * 2; }
}
function area(box: Box): number { return box.width * box.height; }
console.log(area(new Box(3)));
