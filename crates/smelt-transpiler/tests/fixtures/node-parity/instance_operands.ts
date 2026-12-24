// `instanceof` asks a value of any type, and a class no value of a program belongs to.
class A { x = 1; }
const f = (n: number): number => n;
const xs = [1, 2];
const pair: [number, string] = [1, "a"];
const big: unknown = 10n;
function un(v: unknown): string { return `${v instanceof Event} ${v instanceof ReadableStream} ${v instanceof Map}`; }
console.log(un(f), un(xs), un(new Map()), un(new A()));
const any1: object = xs;
const any2: object = f;
console.log(xs as object instanceof Map, pair as object instanceof A, any1 instanceof Map, any2 instanceof Map, any2 instanceof A, any2 instanceof Date);
type V = number[] | Map<string, number> | (() => number) | bigint | A;
function kind(v: V): string {
  if (typeof v === "bigint") return "bigint";
  if (v instanceof Map) return "map" + v.size;
  if (v instanceof A) return "A" + v.x;
  if (v instanceof Function) return "function" + v();
  return "list" + v.length;
}
console.log([[1], new Map<string, number>(), () => 7, 3n, new A()].map((v) => kind(v as V)).join());
console.log(xs instanceof Map, f instanceof Map, f instanceof A, pair instanceof Set, xs instanceof Event, f instanceof Date, f instanceof Error, xs instanceof Promise);
