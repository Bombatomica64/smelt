import "./block_ahead.ts";
import "./ended.ts";
import "./extended.ts";
import "./merged.ts";
import "./named_ahead.ts";
import "./nested_ahead.ts";
import "./used_around.ts";
interface Base { top: string }
interface Alone extends Base { a: number }
namespace N { export interface Base { inner: number } export interface Kid extends Base { k: string } }
{
  interface Base { block: boolean }
  interface Kid extends Base { k: string }
  type Other = { block: number };
  class Impl implements Base { block = true; m(): string { return "m" + this.block; } }
  const kid: Kid = { block: true, k: "k" }; const other: Other = { block: 3 };
  console.log(kid.block, kid.k, other, new Impl().m());
}
function inFunction(): string {
  interface Base { fn: string }
  interface Kid extends Base { k: string }
  const show = (x: Kid): string => x.fn + x.k;
  return show({ fn: "f", k: "k" });
}
{ interface Pair<T> { one: T } interface More<T> extends Pair<T> { two: T } const m: More<string> = { one: "1", two: "2" }; const f = (x: More<string>): string => x.one + x.two; console.log(f(m)); }
{ interface Pair<T> { uno: T } interface More<T> extends Pair<T> { due: T } const m: More<number> = { uno: 1, due: 2 }; const f = (x: More<number>): number => x.uno + x.due; console.log(f(m)); }
{ type Rec = { p: string }; interface FromAlias extends Rec { q: string } const f = (x: FromAlias): string => x.p + x.q; console.log(f({ p: "p", q: "q" })); }
{ type Rec = { r: string }; interface FromAlias extends Rec { q: string } const f = (x: FromAlias): string => x.r + x.q; console.log(f({ r: "r", q: "q" })); }
const al = (x: Alone): string => x.top + x.a; const nk = (x: N.Kid): string => x.inner + x.k;
console.log(al({ top: "t", a: 1 }), nk({ inner: 2, k: "n" }), inFunction());
{ interface Rows { a: number; b: string } type Less = Omit<Rows, "a">; const f = (x: Less): string => x.b; console.log(f({ b: "less" })); }
{ interface Rows { c: number; d: string } type Less = Omit<Rows, "c">; const f = (x: Less): string => x.d; console.log(f({ d: "lesser" })); const p: Partial<Rows> = {}; console.log(p.d === undefined, Object.keys(p)); }
{ type Lit = "x" | "y"; interface H { l: Lit } const h: H = JSON.parse('{"l":"x"}'); console.log(h.l); }
{ type Lit = "p" | "q"; interface H { l: Lit } const h: H = JSON.parse('{"l":"q"}'); console.log(h.l); }
{ type Call = ((n: number) => number) & { tag: string }; const c: Call = Object.assign((n: number) => n + 1, { tag: "one" }); console.log(c(1), c.tag); }
{ type Call = ((n: string) => string) & { mark: number }; const c: Call = Object.assign((n: string) => n + "!", { mark: 2 }); console.log(c("s"), c.mark); }
