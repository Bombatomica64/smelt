// A field is used where it is, unless something may change it first.

class Leaf {
  n: number = 1;
  items: number[] = [];
  names: Map<string, number> = new Map();
}

class Store {
  items: number[] = [];
  kids: Store[] = [];
  byName: Map<string, number> = new Map();
  seen: Set<string> = new Set();
  sizes: Record<string, number> = {};
  leaf: Leaf = new Leaf();
  next: Store | undefined = undefined;
  self: Store | undefined = undefined;
  label: string = "store";

  add(x: number): number {
    return this.items.push(x);
  }
  // The argument gives the field another array: the push is into the old one.
  refill(): number {
    this.items = [10, 20];
    return 3;
  }
  addRefill(): void {
    this.items.push(this.refill());
  }
  storeRefill(): void {
    this.items[0] = this.refill();
  }
  setAt(i: number, x: number): void {
    this.items[i] = x;
  }
  bump(i: number): void {
    this.items[i] += 1;
  }
  first(): number {
    return this.items[0];
  }
  deep(x: number): number {
    this.leaf.items.push(x);
    this.leaf.names.set("x", x);
    return this.leaf.items.length + this.leaf.n;
  }
  // The object goes into its own list.
  adopt(): number {
    return this.kids.push(this);
  }
  swap(): number[] {
    const kept = this.items;
    this.items = [];
    this.items.push(99);
    return kept;
  }
}

class Live {
  store: number[] = [1];
  reads: number = 0;
  get items(): number[] {
    this.reads += 1;
    this.store = this.store.slice();
    return this.store;
  }
}

class Said {
  owner: Talk;
  constructor(owner: Talk) {
    this.owner = owner;
  }
  toString(): string {
    this.owner.count += 1;
    this.owner.said = [];
    return "said" + this.owner.count;
  }
}

class Talk {
  count: number = 0;
  said: Said[] = [];
  text(): string {
    return this.said.join("+");
  }
}

function pushTo(store: Store, x: number): number {
  store.items.push(x);
  return store.items.length;
}

function give(store: Store): number {
  return store.kids.push(store);
}

function move(from: Store, to: Store): void {
  const taken = from.items.pop();
  if (taken !== undefined) {
    to.items.push(taken);
  }
}

function lastOf(store: Store): number {
  let current = store;
  while (current.next !== undefined) {
    current = current.next;
  }
  return current.items[0];
}

const store = new Store();
console.log(store.add(1), store.add(2), store.first(), store.items.length);
store.addRefill();
console.log(store.items.join(), store.items.includes(20), store.items.includes(3));
store.storeRefill();
console.log(store.items.join());
store.setAt(0, 5);
store.bump(0);
store.bump(1);
console.log(store.items.join(), store.items.pop(), store.items.shift(), store.items.shift());

// Two names for one array, and for one object.
const alias = store.items;
const same = store;
pushTo(same, 7);
alias.push(8);
console.log(pushTo(store, 9), alias.join(), alias === store.items);
const kept = store.swap();
console.log(kept.join(), store.items.join(), kept === alias);

// A list of itself, and a cycle.
console.log(store.adopt(), give(store), store.kids[0] === store, store.kids[1].kids.length);
store.self = store;
store.self.items.push(4);
console.log(store.self.self!.items.join());
move(store, store);
console.log(store.items.join());

console.log(store.deep(6), store.deep(7), store.leaf.names.get("x"), store.leaf.names.size);
store.leaf.n = 40;
console.log(store.leaf.n + 2, store.leaf.items.length > 1 ? "many" : "few");

store.byName.set("a", 1);
store.seen.add("s");
store.sizes["k"] = 3;
store.sizes["k"] += 1;
console.log(store.byName.has("a"), store.byName.get("b"), store.seen.has("s"), store.sizes["k"], "z" in store.sizes);

const tail = new Store();
tail.items.push(77);
store.next = tail;
console.log(lastOf(store));

const live = new Live();
live.items.push(2);
live.items.push(3);
console.log(live.items.length, live.store.join(), live.reads);

const talk = new Talk();
talk.said.push(new Said(talk), new Said(talk));
console.log(talk.text(), talk.count, talk.said.length);

// An empty list, and a hole past the end.
const empty = new Store();
console.log(empty.items.pop(), empty.items.shift(), empty.items[3], empty.items.length);
const fresh = [new Store(), new Store()];
for (const one of fresh) {
  one.leaf.items.push(one.items.length);
}
console.log(fresh.map((one) => one.leaf.items.length).join());

// A fold that starts from the first item keeps the list of the field.
class Sums {
  items: number[] = [4, 2, 1];
  static all: number[] = [];
  difference(): number {
    return this.items.reduce((a, b) => a - b);
  }
  fromTheEnd(): string {
    return this.items.map(String).reduceRight((a, b) => a + b) + this.items.reduceRight((a, b) => a - b);
  }
  growing(): number {
    return this.items.reduce((a, b, i, all) => {
      if (i === 1) this.items.push(10);
      return a + b + all.length;
    });
  }
}
const sums = new Sums();
console.log(sums.difference(), sums.fromTheEnd(), sums.growing(), sums.items.join());
