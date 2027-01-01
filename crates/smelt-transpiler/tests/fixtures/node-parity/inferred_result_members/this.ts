// Methods, getters and closures in a result.
function counter(start: number) {
  return {
    n: start,
    inc() {
      this.n++;
      return this.n;
    },
    label: "c",
  };
}
const c = counter(1);
console.log(c.inc(), c.inc(), c.n, c.label);
const d = counter(5);
d.n = 9;
console.log(d.inc(), c.n, c.inc === d.inc, c.inc === c.inc);
console.log(c, JSON.stringify(c));
function g(k: number) {
  return {
    get twice() {
      return this.k * 2;
    },
    k,
  };
}
const x = g(2);
x.k = 5;
console.log(x.twice, JSON.stringify(x), Object.keys(x).join());
function closure() {
  let v = 1;
  return {
    get: () => v,
    set: (n: number) => {
      v = n;
    },
  };
}
const s = closure();
s.set(4);
console.log(s.get(), closure().get());
export {};
