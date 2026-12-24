// Methods that answer `this` in a generic class.
class Shelf<T> {
  items: T[] = [];
  put(item: T): this { this.items.push(item); return this; }
  last(): T | undefined { return this.items[this.items.length - 1]; }
  count(): number { return this.items.length; }
}
class Named<T> extends Shelf<T> {
  name = "none";
  called(name: string): this { this.name = name; return this; }
}
const a = new Shelf<number | null>().put(3).put(null);
console.log(a.count(), a.items.length, a.items[1]);
const b = new Named<string>().put("x").called("box").put("y");
console.log(b.name, b.last(), b.count(), b instanceof Named);
const c = new Shelf<number>();
console.log(c.put(1) === c, c.put(2).last());
interface Chain<T> { add(item: T): this; size(): number }
class Impl<T> implements Chain<T> {
  held: T[] = [];
  add(item: T): this { this.held.push(item); return this; }
  size(): number { return this.held.length; }
}
const d: Chain<number> = new Impl<number>();
console.log(d.add(1).add(2).size());
const put = c.put.bind(c);
console.log(put(9).last());
class Box<T> {
  readonly v?: T | null;
  constructor(v?: T | null) { this.v = v; }
  or(d: T): T { return this.v ?? d; }
  none(): boolean { return this.v == null; }
}
// A constructor argument left out, and one that is null at a nullable argument.
console.log(new Box<number>(null).or(1), new Box<number>().none(), new Box<number | null>(null).or(2), new Box<number | undefined>(undefined).or(3));
const kept = new Box<string>();
console.log(kept.v, kept.or("d"));
