// A literal with a spread is evaluated among the other operands, in source order.
export {};
const log: string[] = [];
interface Turn { n: number; s: string; q?: number }
let turn: Turn = { n: 0, s: "r" };
const say = (text: string): number => { log.push(text); return log.length; };
const rebind = (): number => { turn = { n: 9, s: turn.s + "x" }; return say("rebind"); };
const store = (): number => { turn.s += "!"; turn.q = (turn.q ?? 0) + 1; return 7; };
function pair(x: number, o: Turn): string { return x + JSON.stringify(o); }
log.length = 0;
console.log(pair(rebind(), { ...turn, n: 2 }), pair(store(), { ...turn, n: 2 }));
console.log(pair(say("a"), { ...turn, n: say("b") }) + pair(say("c"), { ...turn, s: "l", n: say("d") }), log.join());
// a getter of a class is its prototype's, and a rest pattern's copy is its own
interface Sized { n: number; unit: string }
class Shown { n = 1; get unit(): string { say("proto"); return "s"; } }
const shown: Sized = new Shown(); log.length = 0;
const own = (v: Sized): Sized => ({ ...v, unit: "own" });
console.log(own(shown).n, log.join());
function without(data: unknown, key: string): unknown {
  const { [key]: gone, ...rest } = data as Record<string, unknown>;
  return { ...rest, [key]: say("call") };
}
console.log(JSON.stringify(without({ a: 1, get c() { return say("getter"); } }, "a")), log.join());
// the object is replaced: a field, a variable, a parameter, an element, a value of a Map
class C { n = 1; s: string; constructor(s: string) { this.s = s; } }
const said = (x: unknown): number => { console.log("said", JSON.stringify(x)); return 7; };
// a class instance in a typed field, replaced
interface Holder { c: C; d: Record<string, number> }
const h: Holder = { c: new C("one"), d: { k: 1 } };
const sw = (): number => { h.c = new C("two"); return 5; };
console.log({ ...h.c, m: sw() }, h.c.s);
const sd = (): number => { h.d = { z: 2 }; return 6; };
console.log({ ...h.d, m: sd() }, JSON.stringify(h.d));
// class instance variable replaced
let cc = new C("x"); const rc = (): number => { cc = new C("y"); return 1; };
console.log({ ...cc, m: rc() }, cc.s);
// parameter and local, by an assignment in the literal itself
function f(p: C, q: Record<string, number>): void {
  console.log({ ...p, m: (p = new C("later"), 3) }, p.s);
  console.log({ ...q, m: (q = { w: 4 }, 3) }, JSON.stringify(q));
}
f(new C("first"), { v: 1 });
// element of a list replaced
const list: C[] = [new C("l0")]; const rl = (): number => { list[0] = new C("l1"); return 2; };
console.log({ ...list[0]!, m: rl() }, list[0]!.s);
const dl: Record<string, number>[] = [{ a: 1 }]; console.log({ ...dl[0]!, m: (dl[0] = { b: 2 }, 9) }, JSON.stringify(dl));
// Map value replaced
const mp = new Map<string, C>([["k", new C("m0")]]); const rm = (): number => { mp.set("k", new C("m1")); return 2; };
console.log({ ...mp.get("k")!, m: rm() }, mp.get("k")!.s);
// Object.assign, dictionary writes
const e: any = { a: 1 }; const oa = (): number => { Object.assign(e, { a: 2, b: 3 }); return 1; };
console.log({ ...e, m: oa() });
const de: Record<string, number> = { a: 1 }; const dd = (): number => { delete de["a"]; de["q"] = 1; return 1; };
console.log({ ...de, m: dd() }, { ...de, m: Object.assign(de, { t: 5 }).t });
// recursion building the same type
interface T { n: number; kids: number; s: string }
const seen: T[] = [];
function build(t: T, d: number): T { const x: T = { ...t, n: d === 0 ? 0 : build(t, d - 1).n + 1 }; seen.push(x); for (const y of seen) y.kids++; return x; }
const t0: T = { n: 0, kids: 0, s: "t" }; console.log(JSON.stringify({ ...t0, ...build(t0, 2), n: 1 }), JSON.stringify(seen));
seen.push(t0); console.log(JSON.stringify({ ...t0, n: build(t0, 1).n } as T));
// made elsewhere, escaped, written by the maker
function maker(): { o: T; w: () => number } { const o: T = { n: 1, kids: 0, s: "o" }; return { o, w: () => { o.s += "!"; return 3; } }; }
const mk = maker(); const m1: T = { ...mk.o, n: mk.w() }; console.log(m1.s, mk.o.s);
let last: T = t0; function make2(): number { last.s += "#"; last = { n: 1, kids: 0, s: "fresh" }; last.s += "+"; return 4; }
const m2: T = { ...last, n: make2() }; const m3: T = { ...last, n: make2() }; console.log(m2.s, m3.s, last.s);
// optional and nullish sources, nested literals
let on: T | undefined = t0; const cl = (): number => { on = undefined; return 1; }; console.log(JSON.stringify({ ...on, n: cl() }), on === undefined);
const nest = { a: { ...t0, n: (t0.s += "N", 1) }, b: { ...t0, n: said(t0.s) }, ...t0, s: "end" }; console.log(JSON.stringify(nest));
