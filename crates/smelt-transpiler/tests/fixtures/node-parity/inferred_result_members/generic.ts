// Results of generic functions and classes.
function pair<A, B>(a: A, b: B) {
  return { a, b };
}
const p = pair(1, "x");
console.log(p.a + 1, p.b.length, p, JSON.stringify(pair([1], { z: 1 })));
const index = <T, K>(xs: T[], key: (x: T) => K) =>
  xs.map((x) => ({ x, k: key(x) }));
const ix = index(["aa", "b"], (s) => s.length);
console.log(ix, ix[0]!.k + 1);
class Box<V> {
  private v: V;
  constructor(v: V) {
    this.v = v;
  }
  get() {
    return { v: this.v, n: 1 };
  }
}
const q = new Box("s").get();
console.log(q.v.length, q);
export {};
