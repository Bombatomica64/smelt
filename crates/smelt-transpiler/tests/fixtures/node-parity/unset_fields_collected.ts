// Cycles dropped in a loop: the collector takes the objects apart.
class Leaf { constructor(public root: Root, public n: number) {} }
class Root { leaf: Leaf; constructor(n: number) { this.leaf = new Leaf(this, n); } }
class Me { self: Me; constructor(public n: number) { this.self = this; } }
let total = 0; let keep: Root[] = [];
for (let i = 0; i < 50000; i++) {
  const r = new Root(i); total += r.leaf.root.leaf.n; const m = new Me(i); total += m.self.n;
  if (i % 10000 === 0) keep.push(r);
}
console.log(total, keep.map((r) => r.leaf.root.leaf.n).join(","));
