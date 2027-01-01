// Results that hold a type parameter of a class or of a function around them, changed after they were stored.
const kept: unknown[] = [];
class Box<T> {
  item: T;
  constructor(item: T) {
    this.item = item;
  }
  read() {
    return { item: this.item, n: 1 };
  }
  held() {
    const made = { item: this.item, n: 1 };
    kept.push(made);
    return made;
  }
  each(f: (x: number) => void) {
    const rows = [1, 2].map((n) => ({ n, item: this.item }));
    kept.push(rows[0]);
    rows[0].n = 9;
    return rows;
  }
}
const b = new Box("x");
const p = b.read();
kept.push(p);
p.n = 5;
p.item = "y";
console.log(JSON.stringify(kept[0]), kept[0] === p);
const q = b.held();
q.n = 6;
console.log(JSON.stringify(kept[1]), kept[1] === q);
const r = b.each(() => {});
console.log(JSON.stringify(kept[2]), kept[2] === r[0]);
function outer<A>(a: A) {
  const inner = (n: number) => {
    return { n, a };
  };
  const one = inner(1);
  kept.push(one);
  one.n = 7;
  return one.n;
}
console.log(outer("o"), JSON.stringify(kept[3]));
function listed<A>(items: A[]) {
  const rows = items.map((a) => ({ a, n: 0 }));
  for (const row of rows) kept.push(row);
  rows[0].n = 3;
  return rows.length;
}
console.log(listed(["l"]), JSON.stringify(kept[4]));
export {};
