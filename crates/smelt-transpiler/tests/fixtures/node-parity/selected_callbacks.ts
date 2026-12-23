function plain(items: number[], pred: (item: number) => boolean): number { return items.filter(pred).length; }
console.log(plain([1, 2], (v) => v > 1));
function orElse(items: number[], pred?: (item: number) => boolean): number { return items.filter(pred ?? (() => true)).length; }
console.log(orElse([1, 2]), orElse([1, 2], (v) => v > 1));
interface O { map?: (n: number) => string; keep: ((n: number, i: number) => boolean) | null; by?: (a: number, b: number) => number }
function field(items: number[], o: O): string[] { return o.map ? items.map(o.map) : []; }
const o: O = { map: (n) => `#${n}`, keep: (n, i) => n > 1 && i > 0, by: (a, b) => b - a };
console.log(field([1, 2], o), field([1], { keep: null }));
function kept(items: number[], o: O): number[] { return o.keep === null ? items : items.filter(o.keep); }
console.log(kept([1, 2, 3], o), kept([1], { keep: null }));
function bang(items: number[], o: O): string { return items.map(o.map!).join() + items.filter(o.keep!).join() + [...items].sort(o.by!).join(); }
console.log(bang([1, 2, 3], o));
function every(items: number[], pred?: (item: number) => boolean): string {
  if (!pred) return "none";
  items.forEach((n) => pred(n));
  return [items.some(pred), items.every(pred), items.find(pred), items.findIndex(pred), items.map(pred)].join("|");
}
console.log(every([1, 2]), every([1, 2, 3], (v) => v > 1));
function sorted(items: number[], by?: (a: number, b: number) => number): number[] { return by ? [...items].sort(by) : [...items].sort(); }
console.log(sorted([3, 10, 2]), sorted([3, 10, 2], (a, b) => a - b));
function gen<T, R>(items: T[], fn?: (item: T) => R): R[] { return fn === undefined ? [] : items.map(fn); }
console.log(gen([1, 2], (n) => n * 2), gen<string, number>(["a"]));
let calls = 0;
const pick = (): O => { calls++; return o; };
console.log([1, 2].map(pick().map!), calls);
const all = (...xs: unknown[]): number => xs.length; const h = { all };
console.log([1, 2].map(all), [1, 2].map(h.all));
function each(items: number[], cb?: (n: number) => void): void { if (cb) items.forEach(cb); }
let total = 0; each([1, 2, 3], (n) => { total += n; }); each([4]); console.log(total);
function red(items: number[], f?: (a: number, b: number) => number): number { return f ? items.reduce(f, 0) : -1; }
console.log(red([1, 2, 3], (a, b) => a + b), red([]));
function boom(cb?: (n: number) => string): string { try { return [1].map(cb!).join(); } catch (e) { return e instanceof TypeError ? "TypeError" : "other"; } }
console.log(boom((n) => `${n}`), boom());
function counted(items: number[], pred?: (item: number) => boolean): number {
  return pred === undefined ? -1 : items.filter(pred).length;
}
console.log(counted([1, 2], (value) => value > 1), counted([1]));
