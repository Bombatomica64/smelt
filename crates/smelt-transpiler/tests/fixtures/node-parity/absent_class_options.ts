// Optional constructor parameters, bags of T | number, and optional fields.
class Box<T> {
  v?: T;
  constructor(v?: T) { this.v = v; }
  or(d: T): T { return this.v ?? d; }
  has(): boolean { return this.v !== undefined; }
}
console.log(new Box<number>().or(1), new Box<number>(2).or(1), new Box<number | null>(null).or(3), new Box<number | null>().or(4));
console.log(new Box<number | null>(null).has(), new Box<number>().has());
class Bag<T> {
  items: (T | number)[];
  constructor(items: (T | number)[]) { this.items = items; }
  size(): number { return this.items.length; }
}
function bag<T>(x: T): Bag<T> { return new Bag<T>([x, 1]); }
console.log(bag("a").size(), bag("a").items.join());
interface Holder<T> { v?: T | null }
function describe2<T>(h: Holder<T>): string { return h.v === undefined ? "missing" : h.v === null ? "null" : `${h.v}`; }
const h0: Holder<number | null> = {}; const h1: Holder<number | null> = { v: null }; const h2: Holder<number | null> = { v: 3 };
console.log(describe2(h0), describe2(h1), describe2(h2), h0.v === undefined, h1.v === null, h1.v ?? 8, h0.v ?? 9);
