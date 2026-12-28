type F = (n: number) => number;
class Bus<T> {
  items: T[] = [];
  byName: Map<string, T> = new Map();
  add(name: string, item: T): void { this.items.push(item); this.byName.set(name, item); }
  first(): T | undefined { return this.items[0]; }
}
function run(fs: F[], n: number): number[] {
  return fs.map((f) => { if (n < 0) throw new Error("neg"); return f(n); });
}
const bus = new Bus<F>();
bus.add("inc", (n) => n + 1);
bus.add("dbl", (n) => n * 2);
const alias: F[] = bus.items;
alias.push((n) => n - 1);
console.log(bus.items.length, run(bus.items, 5), run(alias, 2));
try { run(bus.items, -1); } catch (e) { console.log((e as Error).message); }
console.log(bus.items.map((f) => { if (f(0) > 100) throw new Error("x"); return f(10); }));
const found = bus.items.find((f) => { if (f(1) === 77) throw new Error("y"); return f(3) === 6; });
console.log(found === bus.byName.get("dbl"), found?.(8));
const kept = bus.items.filter((f) => { if (f(1) === 77) throw new Error("y"); return f(3) > 3; });
console.log(kept.length, kept[0] === bus.first());
const last = alias.pop();
console.log(last?.(1), bus.items.length);
const m: Map<string, F> = bus.byName;
m.set("neg", (n) => -n);
for (const [k, f] of bus.byName) console.log(k, f(4));
const spread = [...bus.items, ...m.values()];
console.log(spread.length, spread.reduce((a, f) => { if (a > 1e6) throw new Error("big"); return a + f(1); }, 0));
const [a, , c] = spread;
console.log(a(1), c(1));
bus.items.sort((x, y) => { if (x(1) === 77) throw new Error("z"); return y(3) - x(3); });
console.log(alias.map((f) => f(3)), alias.indexOf(a), alias.includes(c));
const removed = alias.splice(0, 1);
console.log(removed[0](3), bus.items.length);
