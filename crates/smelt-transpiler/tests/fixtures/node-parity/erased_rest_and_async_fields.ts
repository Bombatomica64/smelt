// Records and instances with rest and async function fields, called after a generic
// body, which knows only the type parameter, handed them on untyped.
interface Rule<T> { mark: (...all: T[]) => string; each: (f: string, ...v: T[]) => Promise<number>; keep: T; one: (v: T) => Promise<T>; maybe?: (...v: T[]) => number; none: (...v: T[]) => void; }
class Held<T> {
  sum: (first: T, ...rest: T[]) => number; name: string;
  constructor(size: (v: T) => number) { this.name = "held"; this.sum = (first, ...rest) => size(first) + rest.reduce((t, r) => t + size(r), 0); }
}
interface Plain { join: (sep: string, ...parts: (string | number)[]) => string; wait: (...n: number[]) => Promise<number[]>; }
function loose<X>(value: X): any { return value; }
function first<X>(items: X[]): any { const all: any = items; return all[0]; }
let seen = 0;
const rule: Rule<number> = { mark: (...all) => all.join("+"), each: async (f, ...v) => f.length + v.length, keep: 2, one: async (v) => v + 1, maybe: (...v) => v.length, none: (...v) => { seen += v.length; } };
const plain: Plain = { join: (sep, ...parts) => parts.join(sep), wait: async (...n) => n.map((x) => x * 2) };
const r = loose(rule), h = loose(new Held<string>((s) => s.length)), p = loose(plain);
console.log(r.mark(1, 2), r.mark(), h.sum("a", "bb"), h.sum("abc"), p.join("-", 1, "b", 3), p.join("-"));
console.log(first([rule]).mark(7, 8, 9), first([new Held<string>((s) => s.length * 2)]).sum("ab", "c"), r.maybe(1, 1, 1), r.none(4, 5), seen);
console.log(typeof r.mark, typeof r.none, r.mark === r.mark);
async function run(): Promise<void> { console.log(await r.each("ab", 1, 2), await r.one(4), await p.wait(1, 2, 3), await first([rule]).each("a")); }
run();
export {};
