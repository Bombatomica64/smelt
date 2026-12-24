let runs = 0;
const base = { n: 1, get x(): number { runs += 1; return this.n; } };
const own = { ...base, get y(): number { return this.n * 100; } };
base.n = 5;
own.n = 7;
console.log(own.x, own.y, runs);
const over = { get x(): number { return -1; }, ...base };
console.log(over.x, over.n, runs);
const again = { ...own };
own.n = 9;
console.log(again.y, own.y);
class P { v = 2; get twice(): number { return this.v * 2; } }
const p = { ...new P() };
console.log(JSON.stringify(p), "twice" in p);
const target = { log: 0, set x(n: number) { this.log = n + 1; } };
Object.assign(target, { x: 4 });
console.log(target.log);
const merged = Object.assign({ z: 0 }, base);
base.n = 6;
console.log(merged.x, merged.n, merged.z);
function build(k: number) {
  const o = { k, get dbl(): number { return this.k * 2; }, set dbl(v: number) { this.k = v; } };
  const c = { ...o, extra: true };
  const put = (v: number): void => { o.dbl = v; };
  put(10);
  return `${c.dbl} ${c.k} ${o.dbl} ${o.k} ${c.extra}`;
}
console.log(build(3));
const { x: taken, ...rest } = base;
console.log(taken, JSON.stringify(rest));
const { n: kept, ...others } = base;
base.n = 8;
console.log(kept, others.x, base.x);
class A { v = 1; get x(): number { return this.v; } set x(n: number) { this.v = n * 2; } }
const a = new A();
const putA = (n: number): void => { a.x = n; };
putA(3);
[1, 2].forEach((n) => { a.x += n; });
const o = { v: 1, get x(): number { return this.v; }, set x(n: number) { this.v = n * 3; } };
const putO = (n: number): void => { o.x = n; };
putO(2);
console.log(a.v, a.x, o.v, o.x);
