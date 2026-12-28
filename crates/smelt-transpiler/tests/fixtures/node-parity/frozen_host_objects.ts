/** Maps, sets, dates, functions and buffers have a level of their own, which no other one
 *  takes; `Object` functions that change a property ask it. */
function t(f: () => unknown): string { try { const r = f(); return "ok " + JSON.stringify(r); } catch (e) { return (e as Error).name + ": " + (e as Error).message; } }
for (const mk of [() => new Uint8Array(2), () => new Uint8Array(0), () => new DataView(new ArrayBuffer(4)), () => new ArrayBuffer(4), () => Buffer.from("a")]) for (const f of [Object.freeze, Object.seal, Object.preventExtensions]) { const v: any = mk(); console.log(v.constructor.name, f.name, t(() => { f(v); return 1; }), Object.isFrozen(v), Object.isSealed(v), Object.isExtensible(v), t(() => { v[0] = 3; return v[0]; }), t(() => { v.q = 3; return v.q; })); }
const o: any = Object.freeze({ a: 1 }), s: any = Object.seal({ a: 1 }), p: any = Object.preventExtensions({ a: 1 }), l: any = Object.freeze([1]);
for (const v of [o, s, p]) console.log(t(() => Object.defineProperty(v, "q", { value: 1, enumerable: true })), "|", t(() => Object.defineProperty(v, "a", { value: 2 })), "|", t(() => Object.defineProperty(v, "a", { value: 1 })), "|", t(() => Object.defineProperty(v, "a", { get() { return 4; } })), "|", t(() => Object.setPrototypeOf(v, null)));
console.log(t(() => Object.defineProperty(l, "0", { value: 2 })), t(() => Object.defineProperty(l, 5, { value: 2 })), t(() => Object.defineProperties(o, { z: { value: 1 } })), t(() => { o.__proto__ = {}; }));
{
const m = Object.freeze(new Map([["a", 1]])) as any;
const s = Object.freeze(new Set([1])) as any;
const f = Object.freeze(function foo() {}) as any;
const d = Object.freeze(new Date(0)) as any;
const c: any = Object.freeze(class Q { static a = 1; });
console.log(Object.isFrozen(m), Object.isFrozen(s), Object.isFrozen(f), Object.isFrozen(d), Object.isFrozen(c));
m.set("b", 2); s.add(3); d.setTime(5); console.log(m.size, s.size, d.getTime());
const m2 = new Map<string, number>(); Object.freeze(m2); console.log(Object.isFrozen(m2), Object.isFrozen(new Map()), Object.isFrozen(m2 as any));
const d2 = new Date(1); Object.freeze(d2); console.log(Object.isFrozen(d2), Object.isFrozen(new Date(1)));
const g = () => 1; Object.freeze(g); console.log(Object.isFrozen(g), Object.isFrozen(() => 1), Object.isFrozen(g as any));
}
export {};
