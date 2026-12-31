// `super.m` read as a value is the ancestor's method: it runs on any instance of the ancestor a call names.
class Shelf<T> {
  items: T[] = [];
  constructor(readonly label: string) {}
  put(item: T): string { this.items.push(item); return `${this.label}:${this.items.length}`; }
  size(): number { return this.items.length; }
  need(at: number): T {
    if (at >= this.items.length) throw new RangeError(`${this.label} has no ${at}`);
    return this.items[at]!;
  }
}
class Names extends Shelf<string> {
  override put(item: string): string { return `names ${super.put(item.trim())}`; }
  plain(): [(item: string) => string, () => number, (at: number) => string] { return [super.put, super.size, super.need]; }
  held(): string { const put = super.put; return put.call(this, " kept "); }
  bound(): (item: string) => string { return super.put.bind(this); }
}
class Short extends Names {
  override put(item: string): string { return `short ${super.put(item.slice(0, 2))}`; }
  over(): (item: string) => string { return super.put; }
  run(): string { return ["ab", "cd"].map((item) => super.put.call(this, item)).join(); }
}
const names = new Names("n");
const short = new Short("s");
const shelf = new Shelf<string>("b");
const [put, size, need] = names.plain();
console.log(put.call(names, " a "), put.call(short, " b "), put.call(shelf, " c "));
console.log(put.apply(shelf, ["d"]), size.call(shelf), size.call(short), size.call(names));
const bound = put.bind(shelf);
console.log(bound("e"), shelf.items.join("|"), short.items.join("|"));
console.log(names.held(), names.bound()("f"), names.items.join("|"));
console.log(short.over().call(names, " long "), short.over().call(short, " wide "));
console.log(short.run(), short.items.join("|"));
console.log(need.call(short, 0), need.call(shelf, 1));
try { need.call(names, 9); } catch (error) { console.log(String(error)); }
// Held in a static field, it does not run on the instance of the code around the call.
class Counter {
  count = 0;
  add(by: number): number { this.count += by; return by; }
}
class Loud extends Counter {
  override add(by: number): number { return super.add(by * 2); }
  above(): (by: number) => number { return super.add; }
}
class Held {
  static run: (by: number) => number = (by) => by;
}
Held.run = new Loud().above();
function outer(this: Counter, by: number): number { return Held.run(by) + this.count; }
const around = new Counter();
console.log(outer.call(around, 3), around.count);
export {};
