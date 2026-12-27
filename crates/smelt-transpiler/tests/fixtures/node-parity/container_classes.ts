// A class that extends Map, using what it inherits.
class Counter extends Map<string, number> {
  bump(key: string): number { const next = (this.get(key) ?? 0) + 1; this.set(key, next); return next; }
  total(): number { let sum = 0; for (const [, v] of this) sum += v; return sum; }
  has2(key: string): boolean { return this.has(key) && this.size > 0; }
}
const c = new Counter();
console.log(c.bump("a"), c.bump("a"), c.bump("b"), c.total(), c.size, c.has2("a"));
c.set("z", 5).set("y", 6);
console.log(c.get("z"), [...c.keys()].join(), c instanceof Map, c instanceof Counter);
c.delete("z"); c.forEach((v, k) => console.log(k, v));
interface Reader { get(key: string): number | undefined; readonly size: number }
function read(r: Reader): string { return `${r.get("a")} ${r.size}`; }
console.log(read(c));
const m: Map<string, number> = c;
m.set("w", 9); console.log(c.get("w"), c.size, m === c);
class Defaults<K, V> extends Map<K, V> {
  private make: (key: K) => V;
  constructor(make: (key: K) => V) { super(); this.make = make; }
  at(key: K): V { let v = this.get(key); if (v === undefined) { v = this.make(key); this.set(key, v); } return v; }
}
const d = new Defaults<string, number[]>((k) => [k.length]);
d.at("abc").push(1); d.at("abc").push(2);
console.log(d.at("abc").join(), d.size, [...d.entries()].map(([k, v]) => k + v.length).join());
class Tags extends Set<string> { addAll(...xs: string[]): this { for (const x of xs) this.add(x); return this; } }
const t = new Tags().addAll("p", "q", "p"); console.log(t.size, t.has("q"), [...t].join());
class Uniq<T> extends Set<T> {
  first(): T | undefined { for (const v of this) return v; return undefined; }
  override add(value: T): this { this.adds += 1; return super.add(value); }
  adds = 0;
}
const u = new Uniq<number>();
u.add(5).add(6).add(5);
console.log(u.first(), u.delete(5), u.first(), u.size, u.adds);
u.forEach((v, k, all) => console.log(v, k, all === u));
u.clear();
console.log(u.first(), u.size);
class Pair<K, V> extends Map<K, V[]> {
  push(key: K, value: V): this {
    const at = this.get(key);
    if (at) at.push(value); else this.set(key, [value]);
    return this;
  }
}
class Named extends Pair<string, number> {
  title: string;
  constructor(title: string, first: [string, number[]][]) { super(first); this.title = title; }
}
const n = new Named("n", [["k", [1]]]).push("k", 2).push("j", 3);
console.log(n.title, [...n.entries()].map(([k, vs]) => `${k}=${vs.join("+")}`).join(), [...n.values()].length);
class Row { id: number; constructor(id: number) { this.id = id; } }
const rows = new Pair<Row, string>();
const row = new Row(1);
rows.push(row, "a").push(row, "b").push(new Row(1), "c");
console.log(rows.size, rows.get(row)?.join(), rows.has(new Row(1)), rows.delete(row), rows.size);
