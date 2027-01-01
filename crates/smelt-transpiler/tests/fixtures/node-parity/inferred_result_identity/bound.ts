// An object bound to a name first, written and kept before it is returned.
const rows = [1, 2].map((i) => {
  const row = { s: "r" + i, i };
  row.i++;
  return row;
});
console.log(rows, rows[1]!.i);
const kept: unknown[] = [];
function mk(i: number) {
  const out = { s: "x", i };
  kept.push(out);
  out.i++;
  return out;
}
const m = mk(1);
m.s = "changed";
console.log(m, kept[0] === m, JSON.stringify(kept));
const once = { v: 1, w: "w" };
const give = () => once;
give().v = 5;
console.log(once.v, give() === once, give() === give());
class H {
  private o = { a: 1, b: "b" };
  get() {
    return this.o;
  }
}
const h = new H();
h.get().a = 4;
console.log(h.get().a, h.get() === h.get());
function part(n: number) {
  const inner = { k: n, l: "l" };
  const out = { inner, n };
  inner.k = 9;
  return out;
}
const p = part(1);
p.inner.l = "m";
console.log(p, JSON.stringify(p));
function maybe(n: number) {
  if (n > 1) return undefined;
  return { a: n, b: "b" };
}
console.log(maybe(1)?.b, maybe(2), maybe(1));
function orNull(n: number) {
  return n > 1 ? null : { a: n, b: "b" };
}
console.log(orNull(1), orNull(2), orNull(1)!.a);
export {};
