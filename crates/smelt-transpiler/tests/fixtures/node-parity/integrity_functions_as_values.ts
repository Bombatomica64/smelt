/** An integrity function of `Object` read as a value sets the level the direct call sets,
 *  and `defineProperty` changes a property that is there and names one by a number. */
function t(f: () => unknown): string { try { const r = f(); return "ok " + JSON.stringify(r); } catch (e) { return (e as Error).name + ": " + (e as Error).message; } }
class P { constructor(public x: number) {} }
const freeze = Object.freeze, isFrozen = Object.isFrozen; const q = freeze(new P(1)) as P; console.log(isFrozen(q), t(() => { (q as { x: number }).x = 2; return q.x; }));
const orig = { a: 1, n: [1] }; const back = [orig].map(Object.freeze)[0] as typeof orig; console.log(back === orig, Object.isFrozen(orig), t(() => { orig.a = 5; return orig; }), t(() => { orig.n.push(2); return orig.n; }));
const deep = (o: Record<string, unknown>): void => { Object.values(o).filter((v) => typeof v === "object" && v !== null).forEach(Object.freeze); };
const d = { a: { b: 1 }, c: [1, 2] }; deep(d); console.log(t(() => { d.a.b = 2; return d; }), t(() => { d.c.push(3); return d; }));
const d2: Record<string, Record<string, number>> = { a: { b: 1 } }; Object.values(d2).forEach(Object.freeze); console.log(t(() => { d2["a"]!["b"] = 2; return d2; }));
const pick = (hard: boolean): (<T>(o: T) => T) => hard ? Object.freeze : Object.seal; for (const h of [true, false]) { const x = pick(h)({ k: 1 }); console.log(Object.isFrozen(x), Object.isSealed(x), t(() => { x.k = 9; return x; })); }
console.log(Object.freeze.name, Object.seal.length, [1, "a"].map(Object.isFrozen));
const u: any = { z: 1 }; Object.defineProperty(u, 5, { value: 7, enumerable: true }); Object.defineProperty(u, "z", { value: 8 }); console.log(u[5], u.z, Object.keys(u));
console.log(Object.hasOwn(new DataView(new ArrayBuffer(4)), "0"), Object.hasOwn(new Uint8Array(1) as any, "0"), Object.hasOwn(new ArrayBuffer(4), "0"));
{
const all = [{ a: 1 }, { a: 2 }].map(Object.freeze) as { a: number }[];
console.log(all.length, Object.isFrozen(all[0]), t(() => { all[0]!.a = 3; return all; }));
const freeze = Object.freeze; const o = freeze({ a: 1 }) as { a: number }; console.log(Object.isFrozen(o), t(() => { o.a = 3; return o; }));
const fs = [Object.seal, Object.preventExtensions]; for (const f of fs) { const x: any = f({ a: 1 }); console.log(Object.isSealed(x), Object.isExtensible(x), t(() => { x.b = 3; return x; })); }
console.log([o, {}].map(Object.isFrozen), [o, {}].filter(Object.isExtensible).length);
}
export {};
