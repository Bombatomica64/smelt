/** What a frozen object says when a write, a new property or a `delete` is refused. */
class Low { a = 1; list = [1]; m() { return 1; } static s = 1; get only() { return 7; } }
class Sub extends Low { b = 2; get only2() { return 1; } }
function t(f: () => void): string { try { f(); return "ok"; } catch (e) { return (e as Error).name + ": " + (e as Error).message; } }
const k: string = "a"; const n: number = 0;
const o = Object.freeze({ a: 1 } as { a: number; z?: number }) as { a: number; z?: number };
const l = Object.freeze([1, 2]) as number[];
const i = Object.freeze(new Sub()) as Sub;
const r = Object.freeze({ a: 1 } as Record<string, number>) as Record<string, number>;
const m = Object.freeze(new Map([["a", 1]])) as any;
const f = Object.freeze(function foo() {}) as any;
const d = Object.freeze(new Date(0)) as any;
const x = Object.freeze({ a: 1 }) as any;
const xl = Object.freeze([1]) as any;
const lit = { get g() { return 1; } } as any;
console.log(t(() => { o.a = 2; }), "|", t(() => { (o as any)[k] = 2; }), "|", t(() => { o.z = 2; }), "|", t(() => { delete o.z; }), "|", t(() => { delete (o as any).a; }));
console.log(t(() => { l[n] = 2; }), "|", t(() => { l[0] = 2; }), "|", t(() => { l[5] = 2; }), "|", t(() => { l.push(2); }), "|", t(() => { l.length = 0; }), "|", t(() => { l.pop(); }), "|", t(() => { l.sort(); }), "|", t(() => { delete l[0]; }));
console.log(t(() => { i.a = 2; }), "|", t(() => { i.b += 2; }), "|", t(() => { (i as any)[k] = 2; }), "|", t(() => { delete (i as any).a; }));
console.log(t(() => { r.a = 2; }), "|", t(() => { r[k] = 2; }), "|", t(() => { r["q" + k] = 2; }), "|", t(() => { delete r[k]; }), "|", t(() => { delete r.a; }));
console.log(t(() => { m.a = 2; }), "|", t(() => { f.a = 2; }), "|", t(() => { d.a = 2; }));
console.log(t(() => { x.a = 2; }), "|", t(() => { x[k] = 2; }), "|", t(() => { x.q = 2; }), "|", t(() => { delete x[k]; }), "|", t(() => { xl[n] = 2; }), "|", t(() => { xl[4] = 2; }), "|", t(() => { delete xl[n]; }));
console.log(t(() => { Object.assign(o, { a: 3 }); }), "|", t(() => { Object.assign(x, { a: 3 }); }), "|", t(() => { x.a++; }));
console.log(t(() => { (i as any).only = 3; }), "|", t(() => { (new Sub() as any).only = 3; }), "|", t(() => { (new Sub() as any).only2 = 3; }), "|", t(() => { lit.g = 3; }));
export {};
