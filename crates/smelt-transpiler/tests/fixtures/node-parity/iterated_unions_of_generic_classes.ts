class Bag<T> {
  items: T[] = [];
  addAll(v: T[] | Set<T>): this { for (const x of v) this.items.push(x); return this; }
  addAny(v?: Iterable<T> | null): number { let n = 0; for (const x of v || []) { this.items.push(x); n++; } return n; }
  pick(c: boolean, a: Iterable<T>, b: T[]): number { let n = 0; for (const _ of c ? a : b) n++; return n; }
  slot(c: boolean, a: Set<T>, b: T[]): number { const it: Iterable<T> = c ? a : b; return [...it].length + Array.from(it).length; }
  mixed(v: Map<string, T> | [string, T][]): string { let s = ""; for (const [k] of v) s += k; return s; }
}
function loop<T>(v: T[] | Set<T>): string { let s = ""; for (const x of v) s += String(x) + ";"; return s; }
const b = new Bag<number>();
console.log(b.addAll([1, 2]).addAll(new Set([3])).items, b.addAny(), b.addAny(null), b.addAny(new Set([4, 5])), b.items.length);
console.log(b.pick(true, new Set([1, 2]), [1]), b.pick(false, new Set([1, 2]), [1]), b.slot(true, new Set([1]), [1, 2]), b.slot(false, new Set([1]), [1, 2]));
console.log(b.mixed(new Map([["a", 1]])), b.mixed([["x", 1], ["y", 2]]), loop([1, 2]), loop(new Set(["q"])));
