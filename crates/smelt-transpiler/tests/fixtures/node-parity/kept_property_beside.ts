// Objects that keep a value beside a property, and objects that do not, read by the
// same code.
interface Own { v: number; tag: string }
interface Wide { v: number | string; tag: string }
interface Loose { v?: number | string | null; tag: string }

function put(o: Wide, v: number | string): void { o.v = v; }
function clear(o: Loose): void { delete o.v; }
function show(o: Own): string {
  const wide: number | string = o.v;
  return `${o.v} ${typeof o.v} ${o.v === 3} ${o.v ? "yes" : "no"} ${String(o.v)} ${JSON.stringify(o.v)} ${wide}`;
}
function same(a: Own, b: Own): boolean { return a.v === b.v; }

const objects: Own[] = [1, 3, 0, 4, 5].map((v) => ({ v, tag: `t${v}` }));
for (const o of objects) console.log(show(o));
put(objects[1]!, "three");
put(objects[2]!, "");
put(objects[3]!, 3);
for (const o of objects) console.log(show(o));
objects[1]!.v = 3;
put(objects[4]!, "five");
put(objects[4]!, 3);
for (const o of objects) console.log(show(o));
put(objects[0]!, "x");
put(objects[2]!, "x");
for (const a of objects) console.log(objects.map((b) => same(a, b)).join(" "));

// A property that was deleted, and written again.
const gone: Own = { v: 3, tag: "gone" };
clear(gone);
console.log(typeof gone.v, gone.v === 3, gone.v ? 1 : 2);
gone.v = 3;
console.log(typeof gone.v, gone.v === 3, gone.v ? 1 : 2, JSON.stringify(gone));

// The condition of a loop, which asks again every time.
function turns(o: Own, stop: number): number {
  let count = 0;
  while (o.v !== "stop" as unknown && count < 10) {
    count += 1;
    if (count === stop) put(o, "stop");
  }
  return count;
}
console.log(turns({ v: 1, tag: "a" }, 3), turns({ v: 1, tag: "a" }, 20));

// A property read after a call that changes it, and before.
function around(o: Own): string {
  const first: unknown = o.v;
  put(o, "changed");
  const second: unknown = o.v;
  o.v = 9;
  return `${String(first)} ${String(second)} ${String(o.v)}`;
}
console.log(around({ v: 7, tag: "a" }));

// In a `try`, with a wider type that may not have the value either.
function wider(o: Loose, own: Own): string {
  try {
    o.v = null;
    const taken: number | null = own.v;
    return `${taken} ${own.v === null as unknown}`;
  } catch (e) {
    return "thrown";
  } finally {
    o.v = 2;
  }
}
const both: Own = { v: 1, tag: "both" };
console.log(wider(both, both), wider({ tag: "other" }, both), show(both));

// Optional chains.
function chained(o: Own | undefined): string {
  return `${typeof o?.v} ${o?.v === 3} ${String(o?.v)}`;
}
const held: Own = { v: 3, tag: "held" };
console.log(chained(undefined), "|", chained(held));
put(held, "kept");
console.log(chained(undefined), "|", chained(held));

// A class and its subclass, one of which keeps a value.
class Shape {
  v: number;
  tag: string;
  constructor(v: number) { this.v = v; this.tag = "shape"; }
  told(): string { return `${this.v} ${typeof this.v} ${this.v === 3}`; }
}
class Round extends Shape {
  constructor(v: number) { super(v); this.tag = "round"; }
}
const shapes: Shape[] = [new Shape(3), new Round(3), new Shape(4), new Round(4)];
put(shapes[2]!, "four");
put(shapes[3]!, "four");
for (const shape of shapes) console.log(shape.told(), show(shape), shape.v === 3);

// Two properties of one object, one kept.
interface Pair { a: number; b: number }
interface WidePair { a: number | string; b: number | string }
function widen(p: WidePair, key: "a" | "b"): void { if (key === "a") p.a = "A"; else p.b = "B"; }
function equal(p: Pair): string { return `${p.a === p.b} ${p.a}${p.b}`; }
const pairs: Pair[] = [{ a: 1, b: 1 }, { a: 1, b: 1 }, { a: 1, b: 1 }];
widen(pairs[1]!, "a");
widen(pairs[2]!, "b");
for (const pair of pairs) console.log(equal(pair));
