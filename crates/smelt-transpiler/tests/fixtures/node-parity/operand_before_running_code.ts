// An operand keeps the value it had before a later one runs code that writes the
// variable. Each later operand here runs it in another way.
function pair(first: number, second: unknown): string {
  return `${first},${String(second)}`;
}

class Square {
  run: () => void;
  constructor(run: () => void) { this.run = run; }
  area(): number { this.run(); return 1; }
  set side(length: number) { this.run(); }
}
class Circle {
  run: () => void;
  constructor(run: () => void) { this.run = run; }
  area(): number { this.run(); return 2; }
}

function unionMethod(round: boolean): string {
  let n = 1;
  const write = () => { n = n + 10; };
  const shape: Square | Circle = round ? new Circle(write) : new Square(write);
  return pair(n, shape.area()) + ";" + n;
}
function classSetter(): string {
  let n = 1;
  const square = new Square(() => { n = 11; });
  return pair(n, (square.side = 7)) + ";" + n;
}
function literalSetter(): string {
  let n = 1;
  const o = { a: 0, set v(x: number) { n = 12; } };
  return pair(n, (o.v = 7)) + ";" + n;
}
function untypedSetter(): string {
  let n = 1;
  const o: any = { set v(x: number) { n = 13; } };
  return pair(n, (o.v = 7)) + ";" + n;
}
function computedSetter(key: string): string {
  let n = 1;
  const o: any = { set v(x: number) { n = 14; } };
  return pair(n, (o[key] = 7)) + ";" + n;
}
function chosenMember(key: "size" | "area"): string {
  let n = 1;
  class Shape {
    size = 2;
    get area(): number { n = 25; return 7; }
    set area(wanted: number) { n = wanted; }
  }
  const shape = new Shape();
  return pair(n, shape[key]) + ";" + pair(n, (shape[key] = 26)) + ";" + n;
}
function spreadGetter(): string {
  let n = 1;
  const o = { get v() { n = 15; return 9; } };
  return pair(n, Object.keys({ ...o }).length) + ";" + n;
}
function values(): string {
  let n = 1;
  const o = { get v() { n = 16; return 1; } };
  return pair(n, Object.values(o).length) + ";" + n;
}
function entries(): string {
  let n = 1;
  const o = { get v() { n = 17; return 1; } };
  return pair(n, Object.entries(o).length) + ";" + n;
}
function toJson(): string {
  let n = 1;
  const o = { toJSON() { n = 18; return 1; } };
  return pair(n, JSON.stringify(o).length) + ";" + n;
}
function toNumber(): string {
  let n = 1;
  const o: any = { valueOf() { n = 19; return 4; } };
  return pair(n, +o) + ";" + n;
}
function toPrimitive(): string {
  let n = 1;
  const o: any = { [Symbol.toPrimitive]() { n = 20; return 9; } };
  return pair(n, +o) + ";" + n;
}
function less(): string {
  let n = 1;
  const o: any = { valueOf() { n = 21; return 4; } };
  return pair(n, o < 5) + ";" + n;
}
function joined(): string {
  let n = 1;
  const items: any[] = [{ toString() { n = 22; return "j"; } }];
  return pair(n, items.join("-")) + ";" + n;
}
function extreme(): string {
  let n = 1;
  const o: any = { valueOf() { n = 23; return 5; } };
  return pair(n, Math.max(o, 2)) + ";" + n;
}
function concatenated(): string {
  let n = 1;
  const o: any = { toString() { n = 24; return "x"; } };
  return [n, "a".concat(o), n].join() + ";" + n;
}
function staticMember(): string {
  let n = 1;
  class Counter { static get size(): number { n = 27; return 7; } static set size(wanted: number) { n = wanted; } }
  return pair(n, Counter.size) + ";" + pair(n, (Counter.size = 28)) + ";" + n;
}
function privateMember(): string {
  let n = 1;
  class Counter {
    get #size(): number { n = 29; return 7; }
    set #size(wanted: number) { n = wanted; }
    use(): string { return pair(n, this.#size) + ";" + pair(n, (this.#size = 30)); }
  }
  return new Counter().use() + ";" + n;
}
function updated(): string {
  let n = 1;
  class Counter {
    held = 0;
    get size(): number { n += 10; return this.held; }
    set size(wanted: number) { n += 100; this.held = wanted; }
  }
  const counter = new Counter();
  return pair(n, (counter.size += 1)) + ";" + pair(n, counter.size++) + ";" + pair(n, ++counter.size) + ";" + n;
}
function iterated(): string {
  let n = 1;
  class Bag { *[Symbol.iterator](): Generator<number> { n += 10; yield 1; yield 2; } }
  return pair(n, [...new Bag()].length) + ";" + pair(n, Array.from(new Bag()).length) + ";" + pair(n, Math.max(...new Bag())) + ";" + n;
}
function taggedText(): string {
  let n = 1;
  class Tagged { get [Symbol.toStringTag](): string { n += 10; return "T"; } }
  return pair(n, Object.prototype.toString.call(new Tagged())) + ";" + pair(n, `${new Tagged()}`) + ";" + n;
}
function textFromGetter(): string {
  let n = 1;
  class Shown { get toString(): () => string { n = 31; return () => "t"; } }
  return pair(n, `${new Shown()}`) + ";" + n;
}
function destructured(): string {
  let n = 1;
  let v = 0;
  const o = { get v() { n = 32; return 5; } };
  return pair(n, ({ v } = o).v) + ";" + n + ";" + v;
}
function filled(): string {
  let n = 1;
  const width: any = { valueOf() { n += 10; return 3; } };
  return pair(n, "a".padStart(width)) + ";" + pair(n, "a".repeat(width)) + ";" + n;
}
console.log(unionMethod(true), unionMethod(false));
console.log(staticMember(), privateMember(), updated(), iterated());
console.log(taggedText(), textFromGetter(), destructured(), filled());
console.log(classSetter(), literalSetter(), untypedSetter(), computedSetter("v"));
console.log(chosenMember("area"), chosenMember("size"));
console.log(spreadGetter(), values(), entries(), toJson());
console.log(toNumber(), toPrimitive(), less(), joined(), extreme(), concatenated());

// A spread copies its object before a later property runs code that writes it.
interface Point { a: number; b: number }
function changing(later: (point: Point) => any, read: (value: any) => unknown): string {
  const point: Point = { a: 1, b: 2 };
  const value = later(point);
  return JSON.stringify({ ...point, s: read(value) });
}
function spreadThenText(): string {
  const point: Point = { a: 1, b: 2 };
  const o: any = { toString() { point.a = 90; return "t"; } };
  return JSON.stringify({ ...point, s: `${o}` });
}
function spreadThenJoin(): string {
  const point: Point = { a: 1, b: 2 };
  const o: any = { toString() { point.a = 91; return "t"; } };
  return JSON.stringify({ ...point, s: [o].join() });
}
function spreadThenNumber(): string {
  const point: Point = { a: 1, b: 2 };
  const o: any = { valueOf() { point.a = 92; return 4; } };
  return JSON.stringify({ ...point, s: o * 2 });
}
function spreadThenGetter(): string {
  const point: Point = { a: 1, b: 2 };
  const o = { get w(): number { point.a = 93; return 4; } };
  return JSON.stringify({ ...point, s: o.w });
}
function spreadThenUntypedGetter(): string {
  const point: Point = { a: 1, b: 2 };
  const o: any = { get w(): number { point.a = 94; return 4; } };
  return JSON.stringify({ ...point, s: o.w });
}
function spreadThenKey(): string {
  const point: Point = { a: 1, b: 2 };
  const key: any = { toString() { point.a = 95; return "k"; } };
  const table: any = { k: 3 };
  return JSON.stringify({ ...point, s: table[key] });
}
console.log(changing(point => ({ get w() { point.a = 89; return 1; } }), value => value.w));
console.log(spreadThenText(), spreadThenJoin(), spreadThenNumber());
console.log(spreadThenGetter(), spreadThenUntypedGetter(), spreadThenKey());

// A replacer writes the list that `JSON.stringify` was given.
const rows: { id: number; tags: string[] }[] = [{ id: 1, tags: ["a"] }, { id: 2, tags: ["b"] }];
console.log(JSON.stringify(rows, (key, value) => {
  if (key === "0" && rows.length === 2) {
    rows[1].tags.push("x");
    rows[1].id = 5;
    rows.push({ id: 3, tags: [] });
  }
  return value;
}), rows.length);
console.log(JSON.stringify(rows[1].tags, (key, value) => { if (key === "0") rows[1].tags.push("y"); return value; }), rows[1].tags.length);
