// An object with a call signature and members of its own, where a plain function is wanted.
interface Tagged { (x: number): number; tag: string }
interface Hook { (x: number): number }
type Fn = (x: number) => number;
const t: Tagged = Object.assign((x: number) => x + 1, { tag: "t" });
function req(g: Hook): number { return g(1); }
function opt(g?: Fn): number { return g ? g(2) : -1; }
function nul(g: Hook | null): number { return g ? g(3) : -1; }
function def(g: Hook = (x) => x * 10): number { return g(4); }
function rest(...gs: Hook[]): number { return gs.map((g) => g(5)).length; }
class K { h?: Hook; constructor(h?: Hook) { this.h = h; } run(g?: Hook): number { return (g ?? this.h!)(6); } }
console.log(req(t), opt(t), nul(t), def(t), def(), rest(t, t), new K(t).run(), new K().run(t));
function maybe(g?: Hook): number { return g ? g(1) : -1; }
const mt: Tagged | undefined = Date.now() > 0 ? t : undefined;
let h: Hook | undefined = t; console.log(h(1)); h = undefined; h = mt; console.log(maybe(mt), h ? h(2) : 0);
const o: { cb?: Hook } = { cb: t }; console.log(o.cb!(7));
const give = (): Hook | undefined => t; console.log(give()!(8));
const xs: (Hook | undefined)[] = [t, undefined]; console.log(xs.length, xs[0]!(9));
interface Opt { (x: number): number; tag?: string }
const a: { cb: Fn; name: string } = { cb: t, name: "n" }; console.log(a.cb(1));
const b: { cb?: Opt } = { cb: (x) => x * 2 }; console.log(b.cb!(4), b.cb!.tag);
const d: Record<string, Fn> = { one: t }; console.log(d["one"]!(2));
const l: Fn[] = [t, (x) => x]; console.log(l.map((f) => f(3)).join());
const m = new Map<string, Fn>([["k", t]]); console.log(m.get("k")!(5));
function pick(c: boolean): Fn { return c ? t : (x) => x; } console.log(pick(true)(6), pick(false)(6));
interface Cb<T> { (x: T): T; last: T }
const w: Cb<string> = Object.assign((x: string) => x + "!", { last: "l" }); console.log(w.last, w("n"));
function call<T>(c: Cb<T>, x: T): T { return c(x); } console.log(call(w, "z"));
