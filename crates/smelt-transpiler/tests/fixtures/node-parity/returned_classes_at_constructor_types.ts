// A class made by a function where a constructor type is expected.
interface Shape { area(): number }
type Maker = new (side: number) => Shape;
function square(scale: number) {
  return class Square { constructor(private side: number) {} area() { return this.side ** 2 * scale; } };
}
function boxes() { class Box { constructor(public items: string[], public label = "box") { items.push(label); } area() { return this.items.length; } } return { Box }; }
function build(C: Maker, side: number): Shape { return new C(side); }
function pick(big: boolean): Maker { return big ? square(10) : square(1); }
const S = square(1), T = square(2);
const slot: Maker = T;
const table: { [key: string]: Maker } = { s: S, t: T };
const list: Maker[] = [S, T];
const s = build(S, 3), t = build(square(5), 3);
console.log(s.area(), t.area(), new slot(3).area());
console.log(new table.s(2).area(), new table.t(2).area(), list.map((C) => new C(1).area()), pick(true).name, new (pick(true))(2).area());
function optional(C?: Maker) { return C ? new C(4).area() : -1; }
console.log(optional(S), optional());
const log: string[] = [];
const { Box } = boxes();
function fill(C: new (items: string[]) => Shape) { return new C(log).area(); }
console.log(fill(Box), fill(boxes().Box), log);
class Strict { static make() { return class Checked { constructor(n: number) { if (n < 0) throw new RangeError("negative"); } area() { return 1; } }; } }
try { build(Strict.make(), -1); } catch (error) { console.log((error as Error).message); }
class Plain { constructor(private side: number) {} area() { return this.side; } }
const plain: Maker = Plain;
console.log(plain.name, new plain(6).area(), build(Plain, 7).area());
