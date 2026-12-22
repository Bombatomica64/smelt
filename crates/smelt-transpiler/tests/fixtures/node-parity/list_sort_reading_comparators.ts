// Comparators that read the list they sort, reached through their own
// parameters, a coercion or an index.
interface Node { rank: number; children: Node[] }
class Key {
  name: string;
  owner: Key[];
  constructor(name: string, owner: Key[]) {
    this.name = name;
    this.owner = owner;
  }
  toString(): string { return this.name + this.owner.length; }
}
class Plain {
  keys: Key[];
  constructor(keys: Key[]) {
    this.keys = keys;
  }
}

// The list is reached through the comparator's own parameters.
function selfList(): void {
  const xs: unknown[] = [[0, 0], [0]];
  xs.push(xs);
  xs.sort((a, b) => (a as unknown[]).length - (b as unknown[]).length);
  console.log(xs.length, (xs[0] as unknown[]).length, xs[2] === xs);
}

function throughRecords(): void {
  const nodes: Node[] = [];
  nodes.push({ rank: 2, children: nodes }, { rank: 1, children: nodes });
  nodes.sort((a, b) => a.children.length + a.rank - b.children.length - b.rank);
  console.log(nodes.map((n) => n.rank).join());
}

function coerced(): void {
  const keys: Key[] = [];
  keys.push(new Key("b", keys), new Key("a", keys));
  keys.sort((a, b) => (`${a}` < `${b}` ? -1 : 1));
  console.log(keys.map((k) => k.name).join());
  keys.reverse();
  keys.sort((a, b) => (String(a) < String(b) ? -1 : 1));
  console.log(keys.map((k) => k.name).join());
  const owner = new Plain(keys);
  owner.keys.sort((a, b) => ("" + a < "" + b ? 1 : -1));
  console.log(keys.map((k) => k.name).join());
}

function erased(values: unknown[]): void {
  values.sort((a, b) => (`${a}` < `${b}` ? -1 : 1));
  console.log(values.map((v) => String(v)).join());
}

// Only scalars are read: sorted in place, whatever the captures.
function scalars(step: number): void {
  const ranks: Node[] = [{ rank: 3, children: [] }, { rank: 1, children: [] }];
  const again = ranks;
  again.sort((a, b) => (a.rank - b.rank) * step);
  ranks.sort((a, b) => (a.rank - b.rank) * step);
  console.log(again.map((n) => n.rank).join());
}

scalars(1);
selfList();
throughRecords();
coerced();
const order: number[] = [2, 0, 1];
order.sort((a, b) => order[a] - order[b]);
console.log(order.join());
const holder: unknown[] = [];
holder.push({ toString: () => "b" + holder.length }, { toString: () => "a" + holder.length });
erased(holder);
