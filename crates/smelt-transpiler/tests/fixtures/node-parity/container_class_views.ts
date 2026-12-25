class Counter extends Map<string, number> {
  label = "c";
  bump(k: string): this { return this.set(k, (this.get(k) ?? 0) + 1); }
}
class Tags extends Set<string> {}
class Pair<K, V> extends Map<K, V[]> {
  push(k: K, v: V): void { const at = this.get(k); if (at) at.push(v); else this.set(k, [v]); }
}
const c = new Counter().bump("a").bump("b").bump("a");
const t = new Tags(["x", "y", "x"]);
const p = new Pair<string, number>();
p.push("k", 1); p.push("k", 2);
console.log(c); console.log(t); console.log(p); console.log(new Tags(), new Counter());
console.log({ inner: { c } }, [t]);
console.log(String(c), `${t}`, Object.prototype.toString.call(c));
console.log(JSON.stringify(c), Object.keys(c).join(), Object.keys(t).length);
const u: unknown = c;
console.log(u); console.log(u instanceof Map, u instanceof Set, u instanceof Counter, String(u), Object.prototype.toString.call(u));
const v: unknown = new Map([["a", 1]]);
console.log(v instanceof Map, v instanceof Counter);
function total(m: Map<string, number>): number { let n = 0; for (const x of m.values()) n += x; return n; }
function sizeOf<K, V>(m: ReadonlyMap<K, V>): number { return m.size; }
function join(s: Iterable<string>): string { return [...s].join("+"); }
console.log(total(c), sizeOf(c), sizeOf(p), join(t), new Map(c).size, new Set(t).size);
const either: Map<string, number> | string = c;
console.log(typeof either === "string" ? "s" : either.size);
const maybe: Map<string, number> | undefined = c;
console.log(maybe?.get("a"), [...c].length, Array.from(t).join());
