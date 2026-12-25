class Bag<T> {
  items: T[] = [];
  put(x: T): this { this.items.push(x); return this; }
  each(f: (x: T, bag: this) => void): void { for (const x of this.items) f(x, this); }
  plain(f: (x: T) => void): void { for (const x of this.items) f(x); }
  sized(f: (x: T, bag: Bag<T>) => void): void { for (const x of this.items) f(x, this); }
}
class Sub<T> extends Bag<T> { extra = 1; }
const b = new Bag<number>().put(1).put(2);
b.each((x, s) => console.log(x, s === b));
b.plain((x) => console.log(x));
b.sized((x, s) => console.log(x, s.items.length));
const s = new Sub<number>().put(3);
s.plain((x) => console.log(x));
s.sized((x, o) => console.log(x, o.items.length));
s.each((x, o) => console.log(x, o === s, o.extra));
const w = new Sub<string>().put("q");
w.each((x, o) => console.log(x, o === w, o.extra));
class Counts extends Bag<number> { total(): number { let n = 0; this.each((x) => { n += x; }); return n; } }
const k = new Counts().put(4).put(5);
k.each((x, o) => console.log(x, o === k, o.total()));
k.plain((x) => console.log(x)); const show = (x: number): void => console.log("show", x); k.plain(show); b.plain(show);
class Outer<T> {
  bag = new Bag<T>();
  lists = new Bag<T[]>();
  run(f: (x: T) => void): void { this.bag.plain(f); this.bag.each((x, bag) => { f(x); console.log(bag.items.length); }); this.lists.plain((xs) => xs.forEach((x) => f(x))); }
}
const o = new Outer<string>(); o.bag.put("m"); o.lists.put(["n", "p"]); o.run((x) => console.log(x));
const mixed = new Bag<string | number>().put("u").put(1); mixed.plain((x) => console.log(typeof x));
const anys = new Bag<unknown>().put("u").put(1); anys.plain((x) => console.log(typeof x));
const rec = new Bag<{ id: number }>().put({ id: 3 }); rec.plain((x) => console.log(x.id)); rec.plain(({ id }) => console.log(id));
class Bus<T> {
  subs: ((x: T) => void)[] = [];
  last: ((x: T) => void) | undefined;
  on(f: (x: T) => void): this { this.subs.push(f); this.last = f; return this; }
  emit(x: T): void { for (const f of this.subs) f(x); }
}
class Wide<T> extends Bus<T[]> { n = 0; }
const bus = new Bus<number>().on((x) => console.log("a", x)).on((x) => console.log("b", x + 1));
bus.emit(1);
bus.on(show); console.log(bus.last === show, bus.subs.length); bus.emit(4);
const wide = new Wide<number>(); wide.on((xs) => console.log(xs.length)); wide.emit([1, 2]);
const ids = new Bus<{ id: number }>().on(({ id }) => console.log(id));
ids.emit({ id: 8 });

// A callback handed on from one generic class to another at the same parameter.
class Pile<T> { items: T[] = []; put(x: T): this { this.items.push(x); return this; } plain(f: (x: T) => void): void { for (const x of this.items) f(x); } }
class Owner<T> { pile = new Pile<T>(); run(f: (x: T) => void): void { this.pile.plain(f); } }
const owner = new Owner<string>(); owner.pile.put("m").put("n"); owner.run((x) => console.log(x));
const counted = new Owner<number>(); counted.pile.put(4); counted.run((x) => console.log(x + 1));
