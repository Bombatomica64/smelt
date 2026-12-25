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

// A sibling that is the same whenever it is made needs nothing held; one that
// reads what the getter writes does.
const other = { field: 1 };
const table: Record<string, unknown> = { get g(): string { other.field += 1; return "g"; } };
function shown(value: unknown, text: string | number): string { return `${String(value)}:${text}`; }
function sameWhenever(rec: Record<string, unknown>, key: string, n: number): string { return shown(rec[key], "a" + n); }
function readsWritten(rec: Record<string, unknown>): string { return shown(rec["g"], other.field + 1); }
console.log(sameWhenever(table, "g", 4), other.field, readsWritten(table), other.field);

// A getter that answers a function: the call keeps its receiver.
class Router {
  base = "/r";
  asked = 0;
  get redirect(): (path: string, status: number) => string {
    this.asked += 1;
    return (path, status) => `${this.base}${path} ${status}`;
  }
}
function redirected(router: Router): string { return router.redirect("/a", router.asked + 300); }
console.log(redirected(new Router()));

// A getter that answers a function, passed on or called: it runs at its own place.
function called(cb: () => number, k: number): string { return `${cb()} ${k}`; }
class Handlers {
  hits = 0;
  get handler(): () => number { this.hits += 1; return () => 7; }
  get adder(): (k: number) => number { this.hits += 1; return (k) => k + 100; }
  get own(): (k: number) => string { return function (this: Handlers, k: number) { return `${this.hits}/${k}`; }; }
}
function handlers(h: Handlers): string {
  const passed = called(h.handler, h.hits);
  const listed = [h.handler, h.hits].length;
  return `${passed} ${listed} ${h.hits} ${h.handler() + h.hits} ${h.adder(h.hits)} ${h.adder(h.hits + 1)} ${h.own(h.hits + 1)}`;
}
function handlerOfLiteral(): string {
  let n = 0;
  const o = { get handler(): () => number { n += 1; return () => 7; } };
  return called(o.handler, n);
}
console.log(handlers(new Handlers()), handlerOfLiteral());

// A member named like the getter of `Walker`, which can be neither of these: its
// `step` is no string, and it has no `rise`. The read of `step` is held nowhere.
interface Ticket { readonly step: string; readonly code?: number; }
interface Stair { readonly step: number; readonly rise: number; }
function unrelated(ticket: Ticket, stair: Stair): string {
  return `${shown(ticket.step, other.field + 1)} ${three(stair.step, other.field + 2, stair.rise)}`;
}
console.log(unrelated({ step: "s", code: 1 }, { step: 1, rise: 2 }));

// The object such a call is made on is evaluated once.
class Site {
  hits = 0;
  inner = new Router();
  get router(): Router { this.hits += 1; return this.inner; }
}
const site = new Site();
const routers = [new Router(), new Router()];
let turn = 0;
console.log(site.router.redirect("/b", site.hits), site.hits, site.router.redirect("/b", site.inner.asked), site.hits);
console.log(routers[turn++]!.redirect("/c", turn), turn);

// `Bag` has the getter and takes `size` from the class it extends, so it can be
// what is behind `Totals`.
interface Totals { readonly total: number; readonly size: number; }
class Bag extends Map<string, number> {
  asked = 0;
  get total(): number { this.asked += 1; return this.asked * 10; }
}
function throughHost(totals: Totals, bag: Bag): string {
  return three(bag.asked, totals.total, bag.asked);
}
console.log(throughHost({ total: 10, size: 0 }, new Bag()));

// One of two classes, both with the getter.
class Tens { seen = 10; get next(): number { this.seen += 10; return this.seen; } }
function either(m: Meter | Tens): string { return three(m.seen, m.next, m.seen); }
console.log(either(new Meter()), either(new Tens()));

// A read through a class whose subclass has the getter.
abstract class Source { taken = 0; abstract readonly next: number; }
class Counter extends Source { get next(): number { this.taken += 1; return this.taken; } }
function viaBase(source: Source): string { return three(source.taken, source.next, source.taken); }
console.log(viaBase(new Counter()));
