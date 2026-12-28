/** Objects with a store of their own, lists and maps in a dictionary, and a conversion that throws. */
type N = Record<string, number>;
const report = (f: () => unknown): void => { try { console.log("ok", f()); } catch (e) { console.log((e as Error).name, (e as Error).message); } };
class Box { constructor(public d: N) {} } class Lists { constructor(public d: Record<string, number[]>) {} } class Maps { constructor(public d: Record<string, Map<string, number>>) {} } class Keyed { constructor(public d: Record<PropertyKey, number>) {} }
const g: any = { get x() { return this.y + 1; }, y: 2 }, gb = new Box(g); g.y = 5; console.log(gb.d["y"], gb.d["x"]); gb.d["y"] = 6; console.log(g.y, g.x);
const store: any = { a: 1 }, p: any = new Proxy(store, {}), pb = new Box(p); pb.d["a"] = 4; console.log(store.a, p.a); p.a = 5; console.log(pb.d["a"]);
const f: any = Object.freeze({ a: 1 }), fb = new Box(f); report(() => { fb.d["a"] = 2; return 0; }); report(() => { f.a = 2; return 0; }); console.log(fb.d["a"], f.a, Object.isFrozen(fb.d));
const late: any = { a: 1 }, lb = new Box(late); Object.freeze(late); report(() => { lb.d["a"] = 2; return 0; }); report(() => { late.a = 2; return 0; }); console.log(lb.d["a"], late.a, Object.isFrozen(lb.d));
const l: any = { xs: [1] }, xs = l.xs, ls = new Lists(l); xs.push(2); ls.d["xs"].push(3); l.xs.push(4); console.log(l, ls.d, xs, l.xs === xs); l.ys = [9]; ls.d["zs"] = [7]; console.log(ls.d["ys"], l.zs);
const m: any = { m: new Map([["a", 1]]) }, inner = m.m, ms = new Maps(m); inner.set("b", 2); ms.d["m"].set("c", 3); m.n = new Map(); console.log(m.m.size, ms.d["m"].size, inner.size, Object.keys(ms.d));
const u: Record<string, unknown> = { a: 1 }, ub = new Box(u as N); u["b"] = 2; ub.d["c"] = 3; console.log(ub.d, u);
const k: any = { a: 1 }, kb = new Keyed(k); k.b = 2; kb.d["c"] = 3; console.log(kb.d, k);
const sum = (d: N): number => { let t = 0; for (const key in d) t += d[key]; return t; }; const parsed: any = JSON.parse('{"a":1,"b":2}'); console.log(sum(parsed)); parsed.c = 3; console.log(sum(parsed));
// The entry `b` cannot be read as an object: the object is as it was, and takes any value.
interface P { v: N } class Rows { constructor(public d: Record<string, P>) {} }
const bad: any = { a: { v: { w: 1 } }, b: null }, first = bad.a.v; try { console.log(new Rows(bad).d["b"].v["w"]); } catch (e) { console.log((e as Error).name); } first.w = "text"; bad.a = 7; bad.c = 1; console.log(bad, first);
// An object literal inside an untyped one is untyped too, and what is read of it later has every value.
const nested: any = { a: { w: 1 } }; try { nested.a.w = "7"; nested.a["z"] = 2; } catch (e) { console.log("refused"); } const read = new Box(nested.a); console.log(nested, Number(read.d["z"])); nested.a.z = 5; console.log(read.d["z"], nested.a);
const texts: any = { a: { w: 1 } }; try { texts.a.w = "7"; texts.a.q = "8"; } catch (e) { console.log("refused"); } const seen = new Box(texts.a); seen.d["n"] = 1; console.log(seen.d, seen.d["n"], Object.keys(seen.d).join());
interface Held { l: number[]; d: N; p: { w: number } } class Halves { constructor(public d: Record<string, Held>) {} }
const half: any = { a: { l: [1, 2], d: { k: 1 }, p: { w: 1 } }, b: null }, { l: hl, d: hd, p: hp } = half.a; try { console.log(new Halves(half).d["b"].l.length); } catch (e) { console.log("threw"); }
hl.push("odd"); hl[0] = "q"; hd.k = "odd"; hd.z = null; hp.w = "odd"; hp.z = null; console.log(hl, hl.length, hd, hp, Object.keys(hp)); delete hd.k; delete hp.w; console.log(JSON.stringify(half), hl === half.a.l);
// A new object with values of other types has them, whatever type reads it.
const load = (): any => JSON.parse('{"a":"x","b":1,"c":[1]}'), loaded = new Box(load()); console.log(loaded.d, Object.keys(loaded.d), loaded.d["b"], JSON.stringify(loaded.d));
loaded.d["b"] = 2; loaded.d["e"] = 3; delete loaded.d["a"]; console.log(loaded.d, { ...loaded.d }, "a" in loaded.d);
export {};
