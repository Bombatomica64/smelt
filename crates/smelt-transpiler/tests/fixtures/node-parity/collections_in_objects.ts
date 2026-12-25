// Sets and maps held in an object, changed with what the object holds.

class Store {
  seen = new Set<string>();
  sizes = new Map<string, number>();
  label = "a";
  count = 1;

  own(): number {
    this.seen.add(this.label);
    this.sizes.set(this.label, this.count);
    return this.seen.size + this.sizes.size;
  }

  drop(): string {
    return `${this.seen.delete(this.label)} ${this.sizes.delete(this.label)}`;
  }
}

interface Row {
  tags: Set<string>;
  scores: Map<string, number>;
  names: string[];
  best: number;
}

function change(store: Store): string {
  store.seen.add(store.label).add("b");
  store.sizes.set(store.label, store.count).set("b", store.sizes.size);
  const removed = store.seen.delete("missing");
  return `${[...store.seen].join()} ${[...store.sizes].join()} ${removed}`;
}

function rows(row: Row): string {
  row.tags.add(row.names[0]!);
  row.scores.set(row.names[1]!, row.best);
  const had = row.tags.delete(row.names[0]!);
  row.tags.add("last");
  const other = { row };
  other.row.tags.add(other.row.names[1]!);
  const add = (): void => {
    other.row.tags.add(row.names[2]!);
  };
  add();
  return `${had} ${[...row.tags].join()} ${[...row.scores].join()}`;
}

const store = new Store();
const alias = store;
console.log(store.own(), alias.seen.has("a"));
console.log(change(alias), store.drop(), store.seen.size);
store.seen.clear();
store.sizes.clear();
console.log(alias.seen.size, alias.sizes.size);
console.log(rows({ tags: new Set(), scores: new Map(), names: ["x", "y", "z"], best: 7 }));
