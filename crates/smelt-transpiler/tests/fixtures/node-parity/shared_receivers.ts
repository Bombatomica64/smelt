// A list, a record, a map, a set or an object changed in place through a field
// stays the one the field named. The field is not written: it keeps what the
// arguments or the value put there meanwhile.

class Inner {
  v = 1;
  xs: number[] = [1];
}
class Leaf {
  n = 1;
}
class Tree {
  n = 2;
  kids: Leaf[] = [];
}
class Box {
  items: number[] = [1];
  rec: Record<string, number> = { a: 1 };
  names = new Map<string, number>();
  seen = new Set<number>();
  inner = new Inner();
  grid: number[][] = [[1], [2]];
  maybe: number[] | undefined = [1];
  node: Leaf | Tree = new Leaf();
  pair: [number, number] = [1, 2];
  nested: [number, number[]] = [1, [2]];

  swap(): number {
    this.items = [10, 20];
    this.rec = { z: 9 };
    this.names = new Map([["n", 1]]);
    this.seen = new Set([7]);
    this.inner = new Inner();
    this.inner.v = 50;
    this.grid = [[100], [200]];
    this.maybe = [5, 6];
    this.node = new Tree();
    return 3;
  }
  calls(): string {
    const { items, names, seen, grid, inner } = this;
    const maybe = this.maybe!;
    this.items.push(this.swap());
    this.names.set("k", this.swap());
    this.seen.add(this.swap());
    this.inner.xs.push(this.swap());
    this.grid[1]!.push(this.swap());
    this.maybe!.push(this.swap());
    const shortened = this.items;
    this.items.length = this.swap() - 2;
    return JSON.stringify([items, [...names], [...seen], grid, inner, maybe, shortened]);
  }
  writes(): string {
    const { items, rec, grid, inner, node } = this;
    const maybe = this.maybe!;
    this.items[0] = this.swap();
    this.rec["a"] = this.swap();
    this.inner.v = this.swap();
    this.grid[0]![0] = this.swap();
    this.maybe![0] = this.swap();
    this.node.n = this.swap();
    return JSON.stringify([items, rec, grid, inner, maybe, node.n]);
  }
  state(): string {
    return JSON.stringify([this.items, this.rec, [...this.names], [...this.seen], this.inner, this.grid, this.maybe, this.node.n]);
  }
  tuples(): string {
    const held = this.nested[1];
    this.pair[0] = 5;
    this.pair[1] += 1;
    this.nested[0] = 4;
    this.nested[1].push(3);
    this.nested[1][0] = 6;
    return `${JSON.stringify(this.pair)} ${JSON.stringify(this.nested)} ${held.join()}`;
  }
}
for (const run of [(b: Box) => b.calls(), (b: Box) => b.writes(), (b: Box) => b.tuples()]) {
  const box = new Box();
  console.log(run(box));
  console.log(box.state());
}

// The same through a record field and a module constant.
interface Conf {
  items: number[];
  rec: Record<string, number>;
  inner: { v: number; xs: number[] };
  pair: [number, number];
}
const make = (): Conf => ({ items: [1], rec: { a: 1 }, inner: { v: 1, xs: [1] }, pair: [1, 2] });
function refill(c: Conf): number {
  c.items = [10, 20];
  c.rec = { z: 9 };
  c.inner = { v: 50, xs: [60] };
  return 3;
}
function through(c: Conf): string {
  const { items, rec, inner } = c;
  c.items.push(refill(c));
  c.rec["a"] = refill(c);
  c.inner.xs[0] = refill(c);
  c.pair[0] = refill(c);
  c.pair[1] += 1;
  return JSON.stringify([items, rec, inner, c]);
}
const conf = make();
console.log(through(conf));
const confItems = conf.items;
conf.items[1] = refill(conf);
conf.items.push(refill(conf));
console.log(confItems.join(), conf.items.join());
let live = make();
function replaceLive(): number {
  live = make();
  return 4;
}
const firstLive = live;
live.items[0] = replaceLive();
live.inner.v = replaceLive();
console.log(firstLive.items.join(), live.items.join(), firstLive.inner.v, live.inner.v);

// An entry of a record, and a missing one.
const groups: Record<string, number[]> = { odd: [1] };
function regroup(): number {
  groups["odd"] = [0];
  return 7;
}
const odd = groups["odd"]!;
groups["odd"]!.push(regroup());
console.log(odd.join(), groups["odd"]!.join());
try {
  groups["none"]!.push(1);
} catch (error) {
  console.log(error instanceof TypeError, Object.keys(groups).join());
}

// An erased view and another name of the object see a change made in place.
class Bag {
  items: number[] = [];
  add(x: number): void {
    this.items.push(x);
  }
}
const bag = new Bag();
const view: unknown = bag;
bag.add(1);
bag.add(2);
console.log(JSON.stringify(view), (view as Bag).items.length, (view as Bag) === bag);

// A class nothing but a change of its list makes shared.
class Shelf {
  items: number[] = [];
  put(x: number): number {
    return this.items.push(x);
  }
}
const shelf = new Shelf();
const sameShelf = shelf;
sameShelf.put(4);
console.log(shelf.put(5), shelf.items.join(), sameShelf.items.join());

// An array put into a list through its `unknown[]` view is one array.
const rows: number[][] = [[1]];
const loose = rows as unknown[];
loose.push([3, 4]);
rows[1]!.push(5);
(loose[1] as unknown[]).push(6);
console.log(rows[1]!.join(), (loose[1] as unknown[]).join());

// A constructor that changes another instance of its class.
class Peer {
  count = 0;
  list: number[] = [];
  constructor(peer?: Peer) {
    if (peer) {
      peer.count = 5;
      peer.list.push(7);
    }
  }
}
const peer = new Peer();
new Peer(peer);
console.log(peer.count, peer.list.join());

// Changing what a getter returned is no assignment: the setter does not run.
class Account {
  private held = [1];
  sets = 0;
  get list(): number[] {
    return this.held;
  }
  set list(value: number[]) {
    this.sets += 1;
    this.held = value;
  }
}
const account = new Account();
account.list.push(2);
account.list[0] = 5;
console.log(account.list.join(), account.sets);
account.list = [3];
console.log(account.list.join(), account.sets);

// A tuple of a type parameter is a value of its own: a write to it reaches the
// field.
class Slot<T> {
  entry: [T, number];
  constructor(value: T) {
    this.entry = [value, 0];
  }
  count(): number {
    this.entry[1] += 2;
    return this.entry[1];
  }
}
const slot = new Slot("s");
console.log(slot.count(), slot.count(), JSON.stringify(slot.entry));
