class Base { go(x: number): void { console.log("base", x); } run() { this.go(1); } }
class Next extends Base { go(x: number): number { console.log("next", x); return 2; } }
class Third extends Next { go(x: number): number { return super.go(x) + 1; } }
const all: Base[] = [new Base(), new Next(), new Third()];
for (const one of all) { one.go(4); one.run(); }
const r: unknown = all[1].go(7);
console.log(r, new Third().go(1));
interface Runs { go(x: number): void }
const i: Runs = new Next(); i.go(3);
console.log(i.go(3));
abstract class A { abstract f(): void; }
class B extends A { f(): string { return "s"; } }
class C extends A { f(): void { } }
const as: A[] = [new B(), new C()];
for (const a of as) console.log(a.f());
class D { async f(): Promise<void> {} }
class E extends D { async f(): Promise<void> { console.log("E"); } }
const ds: D[] = [new D(), new E()];
(async () => { for (const d of ds) console.log(await d.f()); })();
