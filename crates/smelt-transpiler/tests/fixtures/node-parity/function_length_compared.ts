function padded(names: string[], use: (...args: any[]) => any): string {
  let out = "";
  for (let i = 0; i < use.length; i++) out += names[i];
  return out;
}
function plain(use: (...args: any[]) => any): string {
  return use.length === 0 || use.length === 1 ? "short" : "long";
}
console.log(padded(["a", "b", "c"], (a: string, b: string) => a + b));
console.log(plain((a: string, b: string) => a + b), plain(() => 1));

// A function held in a record, a class, a list, a generic parameter or a union,
// or that may be absent, as the bound of a loop that counts up or down.
type F = (a: number, b: number) => number;
const add: F = (a, b) => a + b;
function field(h: { f: F }, xs: number[]) { let s = 0; for (let i = 0; i < h.f.length; i++) { const v = xs[i]; s += v === undefined ? 100 : v; } return s; }
function down(h: { f: F }, xs: number[]) { let n = h.f.length; let s = 0; while (n > 0) { n = n - 1; const v = xs[n]; s += v === undefined ? 100 : v; } return s; }
function maybe(f: F | undefined, xs: number[]) { if (!f) return -1; let n = f.length; let s = 0; while (n > 0) { n = n - 1; s += xs[n] ?? 100; } return s; }
function inList(fs: F[], xs: number[]) { return (fs[0] as F).length === xs.length; }
function gen<T extends (...a: number[]) => number>(f: T, xs: number[]) { let s = 0; for (let i = 0; i < f.length; i++) s += xs[i] ?? 100; return s + (f.length === xs.length ? 1000 : 0); }
function union(v: F | number[]) { return v.length === 2; }
console.log(field({ f: add }, [7]), down({ f: add }, [7]), maybe(add, [7]), maybe(undefined, []), inList([add], [1, 2]), gen(add, [1, 2]), union(add), union([1]));
class Held {
  f: F;
  constructor(f: F) { this.f = f; }
  count(xs: number[]): number { let s = 0; for (let i = 0; i < this.f.length; i++) s += xs[i] ?? 100; return s; }
}
function listed(fs: F[], xs: number[]): number { let s = 0; for (let i = 0; i < fs[0].length; i++) s += xs[i] ?? 100; return s; }
console.log(new Held(add).count([7]), listed([add], [7]));
interface Base { f: F }
interface Derived extends Base { name: string }
function inherited(h: Derived, xs: number[]): number { let s = 0; for (let i = 0; i < h.f.length; i++) s += xs[i] ?? 100; return s; }
function paired(pair: [F, string], xs: number[]): number { let s = 0; for (let i = 0; i < pair[0].length; i++) s += xs[i] ?? 100; return s; }
console.log(inherited({ f: add, name: "n" }, [7]), paired([add, "n"], [7]));
