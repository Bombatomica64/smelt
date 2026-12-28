export {};
class E extends Error { code = 4; constructor(m: string) { super(m); this.name = "E"; } }
class R extends RangeError { extra = 1; }
class P { #secret = 1; shown = 2; get secret(): number { return this.#secret; } static make(): P { return new P(); } }
class Q extends P { more = [1]; }
const any = (v: unknown): any => structuredClone(v);
const e = any(new E("bad"));
console.log(e.name, e.message, e instanceof E, e instanceof Error, "code" in e, String(e));
const r = any(new R("bad"));
console.log(r.name, r instanceof R, r instanceof RangeError, "extra" in r);
const q = any(new Q());
console.log(q, q instanceof P, "secret" in q, q.secret, Object.keys(q).join());
const sym = Symbol("s");
const o = any({ [sym]: 1, a: { get g() { return 5; } }, u: undefined, d: new Date(5), m: new Map([[{ k: 1 }, new Set([1])]]) });
console.log(o, Object.getOwnPropertySymbols(o).length);
for (const bad of [{ f: () => 1 }, () => 2, { m() { return 1; } }] as unknown[]) {
  try { any(bad); console.log("cloned"); } catch (err) { console.log((err as Error).name); }
}
try { any(Symbol("x")); } catch (err) { console.log((err as Error).name, (err as Error).message); }
const shared = { n: 1 };
const both = any({ a: shared, b: shared });
console.log(both.a === both.b, both.a !== shared);
const loop: any = { name: "loop" }; loop.self = loop;
const copy = any(loop);
console.log(copy.self === copy, copy !== loop);
const boxed = any({ b: new Blob(["x"]), n: 1n, l: [1, 2, 3] });
console.log(boxed);
