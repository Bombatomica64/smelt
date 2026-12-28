/** Fields a class defines on an instance its base already froze: JavaScript defines them,
 *  it does not write them. */
function t(f: () => unknown): string { try { const r = f(); return "ok " + JSON.stringify(r); } catch (e) { return (e as Error).name + ": " + (e as Error).message; } }
class F { a = 1; constructor(how: number) { if (how === 1) Object.preventExtensions(this); if (how === 2) Object.seal(this); if (how === 3) Object.freeze(this); } }
class N extends F { name = "n"; } class S extends F { a = 2; } class U extends F { late?: string; } class Q extends F { #p = 5; get p() { return this.#p; } }
class R extends F { constructor(h: number, public z: number) { super(h); } } class W extends F { w: number; constructor(h: number) { super(h); this.w = 1; } }
let seen = ""; class O extends F { x = (seen += "x", 1); y = (seen += "y", 2); } class M extends N { more = 1; }
for (const h of [0, 1, 2, 3]) console.log(h, t(() => new N(h)), "|", t(() => new S(h)), "|", t(() => new U(h)), "|", t(() => new Q(h).p), "|", t(() => new R(h, 3)), "|", t(() => new W(h)), "|", t(() => new O(h)), seen, "|", t(() => new M(h)));
let log = "";
class R2 extends F { y = (log += "y", 2); constructor(h: number, public z: number) { super(h); } }
class T extends F { constructor(h: number, public a: number) { super(h); } }
class G { u?: string; a = (Object.freeze(this), 1); b = 2; }
class H { a = (Object.preventExtensions(this), 1); b?: number; }
class K extends F { get v() { return this.a; } declare a: number; m() { return 2; } }
class A2 extends Error { constructor(m: string) { super(m); Object.freeze(this); } }
class B2 extends A2 { code = 3; }
class C2 extends A2 { name = "x"; }
for (const h of [0, 1, 2, 3]) console.log(h, t(() => new R2(h, 3)), log, "|", t(() => new T(h, 9)), "|", t(() => new K(h).v));
console.log(t(() => new G()), "|", t(() => new H()), "|", t(() => new B2("q")), "|", t(() => new C2("q")));
class V { protected list: number[] = []; add(n: number): number { this.list.push(n); return n; } }
class X extends V { count = this.add(1); label = `${this.count}`; open = [this.count]; pick = (): number => this.count; }
const made = new X(); made.count = 4; console.log(made.pick(), made.label, made.open, JSON.stringify(made));
export {};
