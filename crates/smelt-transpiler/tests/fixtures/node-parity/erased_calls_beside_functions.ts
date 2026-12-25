// A method called through an erased value, and functions kept beside an object or
// linked to an `unknown[]`, in one program: no method takes the functions.
class Store {
  rows: number[][] = [];
  tags: Map<string, number[]> = new Map();
  keep(rows: number[][]): void { this.rows = rows; }
  mark(tags: Map<string, number[]>): void { this.tags = tags; }
  size(): number { return this.rows.length + (this.rows[0]?.length ?? 0); }
}
const erased: any = new Store();
const rows: any = [[1], [2]];
erased.keep(rows);
rows.push([3]);
rows[0].push(9);
console.log(erased.size());
interface Bare { a: number }
interface WithFns { a: number; fns?: ((n: number) => number)[]; set?: Set<() => string>; map?: Map<string, (n: number) => number> }
const raw: Bare = { a: 1 };
const seen: WithFns = raw;
const list = [(n: number): number => n + 1];
seen.fns = list;
seen.map = new Map([["x", (n: number): number => n * 3]]);
seen.set = new Set([(): string => "s"]);
const again = raw as WithFns;
list.push((n) => n + 100);
const fns = again.fns ?? [];
const second = fns[1];
console.log(fns.length, second(1), again.map?.get("x")?.(5), again.set?.size);
const fs: (() => number)[] = [() => 1];
const wide: unknown[] = fs;
wide.push(() => 2);
const last = fs[1];
console.log(fs.length, last());
