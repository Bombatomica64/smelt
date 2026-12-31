// The properties a spread copies are read where it stands, before those after it are evaluated.
export {};
{
  interface Listed { n: number; s: string; xs: number[] }
  const a: Listed = { n: 1, s: "a", xs: [1] };
  const change = (): number => { a.s = a.s + "!"; a.n++; return 9; };
  const b: Listed = { ...a, n: change() };
  console.log(b.s, a.s, b.n);
  function local(): void {
    const v: Listed = { n: 1, s: "v", xs: [] };
    const edit = (): number => { v.s += "?"; return 7; };
    const w: Listed = { ...v, n: edit() };
    console.log(w.s, v.s, w.n);
    const list = [1, 2]; const push = (): number => list.push(3); const grown = [...list, push()]; console.log(grown);
  }
  local();
}
{
  interface Keyed { n: number; s: string; o?: string }
  const a: Keyed = { n: 1, s: "a" };
  const change = (): number => { a.s = a.s + "!"; a.o = "later"; return 9; };
  const pure = (): number => a.n + 1;
  const b: Keyed = { ...a, n: change() };
  const c: Keyed = { ...a, n: pure() };
  const d: Keyed = { ...b, ...a, n: a.n > 0 ? change() : 3 };
  const e: Keyed = { ...a, n: change(), s: "own" };
  console.log(b, c, d, e);
}
await (async () => {
  interface Plain { n: number; s: string }
  const g: Plain = { n: 1, get s() { console.log("get s"); return "s"; } };
  const h: Plain = { get n() { console.log("get n"); return 1; }, s: "h" };
  const say = (n: number): number => { console.log("say", n); return n; };
  console.log({ ...g, n: say(1) } as Plain);
  const i: Plain = { ...g, s: "mine" }; console.log(i.s, i.n);
  const j: Plain = { ...h, n: say(2) }; console.log(j.n);
  // untyped, class, dictionary
  const u: any = { n: 1, s: "u" }; const cu = () => { u.s += "!"; return 2; };
  console.log({ ...u, n: cu() });
  class C { n = 1; s = "c"; } const cc = new C(); const chc = () => { cc.s += "!"; return 2; };
  console.log({ ...cc, n: chc() });
  const dd: Record<string, string> = { k: "k", l: "l" }; const cd = () => { dd.k += "!"; dd.z = "z"; return "2"; };
  console.log({ ...dd, l: cd() });
  const key = "n"; const w: Plain = { n: 1, s: "w" }; const cw = () => { w.s += "!"; return 2; };
  console.log({ ...w, [key]: cw() }, { ...w, extra: cw() });
  interface Sub extends Plain { t: string } const sb: Sub = { n: 1, s: "s", t: "t" }; const cs = () => { sb.t += "!"; sb.s += "?"; return 2; };
  const r: Sub = { ...sb, n: cs() }; console.log(r);
  const { n: _n, ...rest } = sb; console.log(rest);
  async function later(v: Plain): Promise<void> { const t: Plain = { ...v, n: await Promise.resolve(5) }; console.log(t); }
  const p = later(w); w.s = "after"; await p;
})();
interface Opt { a?: number; b?: string }
interface Gen<T> { v: T; n: number }
const log: string[] = [];
const t = (s: string): string => { log.push(s); return s; };
// nested field source, replaced by the call
const box: { inner: any } = { inner: { x: 1, y: 2 } };
const swap = () => { box.inner = { x: 10, z: 3 }; return 5; };
console.log({ ...box.inner, y: swap() });
const tb: { inner: Gen<string> } = { inner: { v: "v", n: 1 } };
const ts = (): number => { tb.inner = { v: "w", n: 3 }; return 5; };
const g1: Gen<string> = { ...tb.inner, n: ts() }; console.log(g1);
const gm = (): number => { tb.inner.v += "!"; return 6; };
const g2: Gen<string> = { ...tb.inner, n: gm() }; console.log(g2, tb);
// optional keys, deleted and added later
const o: Opt = { a: 1 }; const del = (): string => { delete o.a; return "b"; };
const o1: Opt = { ...o, b: del() }; console.log(o1, "a" in o1, "a" in o);
const add = (): string => { o.a = undefined; return "c"; };
const o2: Opt = { ...o, b: add() }; console.log(o2, "a" in o2, "a" in o);
// conditional sources
const c: any = { p: 1 }; const e: any = { q: 1 }; const mut = () => { c.p++; e.q++; return 0; };
for (const flag of [true, false]) console.log({ ...(flag ? c : e), r: mut() }, { ...(flag && c), r: mut() });
// variable bound long before
const u: any = { s: "u" }; u.s = "changed"; const cu = () => { u.s += "!"; return 1; };
console.log({ first: 0, ...u, n: cu(), ...u, m: cu(), ...u });
// a list spread into an object
const l: any = [1, 2]; const pl = () => { l.push(3); return 1; };
console.log({ ...l, n: pl() });
const tl = [1, 2]; const ptl = () => { tl.push(3); return 1; }; console.log({ ...tl, n: ptl() });
// getters of an untyped object, in order
const h: any = { get g() { return t("g"); }, x: 1 }; console.log({ ...h, x: t("x"), ...h, g: t("own") }, log.join());
// rebinding a variable
let r: Opt = { a: 1 }; const reb = (): string => { r = { a: 9 }; return "z"; }; const r1: Opt = { ...r, b: reb() }; console.log(r1, r);
// in a loop, and in a try
function loop(items: Opt[]): Opt[] { const out: Opt[] = []; for (const i of items) { const step = (): string => { i.a = (i.a ?? 0) + 1; return "l"; }; out.push({ ...i, b: step() }); } return out; }
console.log(loop([{ a: 1 }, {}]));
function thrown(v: any): any { try { return { ...v, n: (() => { v.k = 1; throw new Error("x"); })() }; } catch { return { ...v }; } }
console.log(thrown({ j: 1 }));
class K { a = 1; get gg() { return t("proto"); } m() { this.a++; return this.a; } } const k = new K();
console.log({ ...k, b: k.m() }, { ...k }, log.join());
