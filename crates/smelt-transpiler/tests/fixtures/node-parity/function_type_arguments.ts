// Classes given a function type: methods, callbacks, subclasses, and a value held as `unknown`.
type F = (n: number) => number;
class Em<T> {
  all: T[] = [];
  addAll(fs: T[]): number { for (const f of fs) this.all.push(f); return this.all.length; }
  keep(fs: T[]): void { this.all = fs; }
  find(test: (f: T) => boolean): T | undefined { for (const f of this.all) if (test(f)) return f; return undefined; }
  map<R>(to: (f: T, at: number) => R): R[] { const out: R[] = []; let i = 0; for (const f of this.all) out.push(to(f, i++)); return out; }
  or(other: T): T { return this.all.length > 0 ? this.all[0] : other; }
  last(): T | null { return this.all.length > 0 ? this.all[this.all.length - 1] : null; }
}
class Sub extends Em<F> { run(n: number): number { let s = 0; for (const f of this.all) s += f(n); return s; } }
const dbl: F = (n) => n * 2;
const inc: F = (n) => n + 1;
const e = new Em<F>();
console.log(e.or(inc)(1), e.last() === null);
const own: F[] = [dbl, inc];
console.log(e.addAll(own), e.map((f, i) => f(i + 10)).join(","));
console.log(e.find((f) => f === inc) === inc, e.find((f) => f(1) === 9) === undefined);
const l = e.last();
console.log(l === inc, l ? l(5) : 0);
e.keep(own);
own.push(dbl);
console.log(e.all.length, e.all === own);
const s = new Sub();
s.addAll(own);
console.log(s.run(3), s.or(dbl) === dbl);
const u = new Em<unknown>();
console.log(u.addAll([1, "a"]), u.find((x) => x === "a"), u.map((x) => typeof x).join(","));
const nums = [4, 5];
const v = new Em<unknown>();
console.log(v.addAll(nums), v.or(1));
class Reg<K, V> { m = new Map<K, V>(); set(k: K, v: V): this { this.m.set(k, v); return this; } get(k: K): V | undefined { return this.m.get(k); } }
const r = new Reg<string, F>().set("a", dbl).set("b", inc);
console.log(r.get("a")!(4), r.get("b")?.(4), r.get("c") === undefined, r.m.size);
function hold<T>(x: T): Em<T> { const h = new Em<T>(); h.all.push(x); return h; }
const h = hold(dbl);
console.log(h.all[0](8), h.last() === dbl, hold(3).all[0] + 1);
