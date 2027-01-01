// Declarations, constants, methods, getters and functions in functions.
class C {
  k = 2;
  mk(i: number) {
    return { s: "x" + i, i: i * this.k };
  }
  get pair() {
    return { l: this.k, r: "r" };
  }
  static of(i: number) {
    return { c: new C(), i };
  }
}
const c = new C();
console.log(c.mk(3).s, c.mk(3).i, c.pair.r, C.of(1).c.k);
function outer(k: number) {
  const mk = (i: number) => {
    return { s: "x", i: i + k };
  };
  function md(i: number) {
    return { t: "t", i };
  }
  return mk(1).i + md(2).i;
}
console.log(outer(3));
function mk(i: number) {
  const out = { s: "x", i };
  out.i++;
  return out;
}
const q = mk(1);
console.log(q.i, q.s);
const rows = [1, 2].map((i) => {
  const row = { s: "r" + i, i };
  return row;
});
console.log(rows[1]!.s);
export {};
