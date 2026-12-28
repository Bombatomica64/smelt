/** A copy of a dictionary with a value of another type copies that value too. */
type N = Record<string, number>;
const d: N = { a: 1, b: 2 }, o: any = d; o.a = "text"; o.n = null; o.u = undefined; o.l = [1, "x"];
const spread = { ...d }, more = { z: 0, ...d, b: 9 }, twice = { ...d, ...spread }; spread.b = 7; (spread as any).a = "own"; spread.c = 3;
console.log(d, spread, more, twice, spread.b + spread.c, Object.keys(spread).join());
const into: N = {}; Object.assign(into, d); into.k = 1; const made: N = Object.assign({}, d); made.k = 2; const joined = Object.assign({ q: 1 } as N, d, { b: 5 }); console.log(into, made, joined, d, into.b + made.k + joined.b);
const cloned = structuredClone(d); cloned.b = 8; (cloned as any).l.push(2); console.log(cloned, d, cloned.b, JSON.stringify(cloned));
try { const c = { ...d }; console.log("copied", c.b); } catch (e) { console.log((e as Error).name); }
try { console.log(Object.assign({}, d), structuredClone(d)); } catch (e) { console.log("threw"); }
let keys = ""; for (const k in spread) keys += k; console.log(keys, Object.keys(made), "a" in cloned);
const { b, ...rest } = d; console.log(b, rest, Object.keys(rest).length);
class Box { constructor(public d: N) {} } const raw: any = { p: 1, q: "q" }, box = new Box(raw), copy = { ...box.d }; copy.p = 2; console.log(raw, copy, copy.p);
const tag = Symbol("tag"), keyed: Record<PropertyKey, number> = { a: 1, [tag]: 2 }; (keyed as any).a = "text"; const again = { ...keyed }; again.b = 3; const { b: three, ...left } = again; Object.assign(left, keyed); console.log(JSON.stringify(again), again.b, again[tag], JSON.stringify(left), left[tag], three);
export {};
