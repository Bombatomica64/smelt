class Point {
  constructor(public x: number) {}
}
const tag = Symbol("tag");

function same<T>(a: T): T {
  return a;
}
function wrap<T>(a: T): T[] {
  return [a, a];
}
function apply<T, R>(a: T, f: (x: T) => R): R {
  return f(a);
}
function group<K, V>(k: K, v: V): Map<K, V> {
  const out = new Map<K, V>();
  out.set(k, v);
  out.set(k, v);
  return out;
}
function distinct<T>(a: T, b: T): Set<T> {
  return new Set<T>([a, b, a]);
}
function key<K extends PropertyKey>(k: K): K {
  return k;
}
function count<T, K extends PropertyKey>(items: T[], of: (x: T) => K): Record<K, number> {
  const out = {} as Record<K, number>;
  for (const item of items) {
    const k = of(item);
    out[k] = (out[k] ?? 0) + 1;
  }
  return out;
}
function choose<T>(a: T, other: string | number, pick: boolean): T | string | number {
  const value: T | string | number = pick ? a : other;
  return same(value);
}
function chooseKey<J extends string | number>(j: J, other: string, pick: boolean): string {
  const value: J | string = pick ? j : other;
  const k = key(value);
  return typeof k + String(k);
}

function scalars(x: string | number, y: string | number): void {
  console.log(same(x), wrap(x), apply(x, (v) => typeof v), apply(x, same));
  const map = group(x, y);
  console.log(map.size, map.get(x), map.has(y), distinct(x, y).size, distinct(x, x).size);
}
scalars("1", 1);
scalars(1, 1);
scalars(2.5, "s");

function arms(p: Point | string): void {
  const q = same(p);
  console.log(typeof q === "string" ? q : q.x, JSON.stringify(wrap(p)));
}
arms(new Point(4));
arms("s");

function shared(v: number[] | string): void {
  const w = same(v);
  if (typeof w !== "string") {
    w.push(9);
  }
  console.log(v, w === v);
}
shared([1]);
shared("z");

function callable(f: ((x: number) => number) | number): void {
  const g = same(f);
  console.log(typeof g === "function" ? g(2) : g, g === f);
}
callable((x) => x * 3);
callable(7);

function keys(k: string | number | symbol): void {
  const r = key(k);
  console.log(typeof r, r === k);
}
keys(tag);
keys("q");
keys(1);
const bucket = (n: number): string | number => (n > 2 ? "big" : n);
console.log(JSON.stringify(count([1, 2, 3, 4, 1], bucket)));

console.log(choose(true, "s", false), choose(true, 2, false), choose(true, 2, true));
console.log(chooseKey(7, "s", true), chooseKey(7, "s", false));
