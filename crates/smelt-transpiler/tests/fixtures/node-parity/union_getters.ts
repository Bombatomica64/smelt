// A member read through a union: some arms answer it with a getter, others store it.
class A { n = 0; get v(): number { this.n += 1; return this.n; } }
class B { n = 10; get v(): number { this.n += 10; return this.n; } }
class C { n = 5; v = 100; }
class D extends A { extra = 1; }
class E extends C {}
class M { n = 3; v = 7; tag(): string { return `m${this.n}`; } }
class N { n = 4; v = 8; tag = (): string => `n${this.n}`; }
interface HasNext { n: number; v: number; }
class Text { n = 1; get v(): string { this.n += 1; return `t${this.n}`; } }
class Maybe { n = 1; get v(): number | undefined { this.n += 1; return this.n > 2 ? this.n : undefined; } }
function three(a: number, b: number, c: number): string { return `${a}|${b}|${c}`; }
function allowed(x: A | C): string { const v: number | undefined = x.v; return `${v}`; }
function fallback(x: A | C): number { return (x.v as number | undefined) ?? -1; }
function truthy(x: A | C): string { return x.v ? `yes ${x.n}` : "no"; }
function optional(x?: A | B): string { return `${x?.v} ${x?.n}`; }
function optionalMixed(x: A | C | undefined): string { return x === undefined ? "none" : three(x.n, x.v, x.n); }
function optionalChain(x: A | C | undefined): string { return `${x?.n} ${x?.v} ${x?.n}`; }
function show(a?: number, b?: number, c?: number): string { return `${a}|${b}|${c}`; }
function chainedArguments(x: A | C | undefined): string { return show(x?.n, x?.v, x?.n); }
function chainedBoth(x: A | B | undefined): string { return show(x?.n, x?.v, x?.n); }
function chainedShape(x: A | HasNext | undefined): string { return show(x?.n, x?.v, x?.n); }
interface HasMore { n: number; v: number; more: boolean; }
let ticks = 0;
function shapes(x: HasNext | HasMore): string { return `${three(ticks, x.v, ticks)} ${x.n}`; }
let picks = 0;
function pick(): A | C { picks += 1; return new A(); }
function shaped(x: A | HasNext): string { return three(x.n, x.v, x.n); }
function bounded<T extends A | C>(x: T): string { return three(x.n, x.v, x.n); }
function boundedBoth<T extends A | B>(x: T): string { return three(x.n, x.v, x.n); }
function inherited(x: D | E): string { return three(x.n, x.v, x.n); }
function threeArms(x: A | B | C): string { return three(x.n, x.v, x.n); }
function joined(x: A | Text): string { const v = x.v; return typeof v === "number" ? `number ${v}` : `string ${v}`; }
function sometimes(x: Maybe | C): string { return `${x.v} ${x.v} ${x.n}`; }
function pattern(x: A | C): string { const { v, n } = x; return `${v} ${n}`; }
function listed(xs: (A | C)[]): string { return xs.map((x) => three(x.n, x.v, x.n)).join(" "); }
function called(x: M | N): string { return x.tag(); }
function held(x: M | N): string { const f = x.tag; return typeof f; }
function guarded(x: A | C): string { return x instanceof A ? three(x.n, x.v, x.n) : `plain ${x.v}`; }
function loop(x: A | C): number { let sum = 0; for (let i = 0; i < 3; i += 1) sum += x.v; return sum; }
let hits = 0;
class G { get v(): number { hits += 1; return hits; } }
class T { n = 0; get v(): number { this.n += 1; if (this.n > 1) throw new Error("late"); return this.n; } }
function mixed(x: A | C): string { return three(x.n, x.v, x.n); }
function both(x: A | B): string { return three(x.n, x.v, x.n); }
function global(x: G | C): string { return `${three(x.v, hits, x.v)} ${[hits, x.v, hits].join()}`; }
function thrown(x: T | C): string { try { return three(x.n, x.v, x.v); } catch (e) { return `${(e as Error).message} ${x.n}`; } }
function compound(x: A | C): string { x.n += x.v; const y = x.n; x.n = x.v + x.n; return `${y} ${x.n}`; }
function text(x: A | C): string { return JSON.stringify({ a: x.n, b: x.v, c: x.n, d: [x.v, x.n] }); }
console.log("mixed", mixed(new A()), mixed(new C()));
console.log("both", both(new A()), both(new B()));
console.log("global", global(new G()), global(new C()));
console.log("thrown", thrown(new T()), thrown(new C()));
console.log("compound", compound(new A()), compound(new C()));
console.log("text", text(new A()), text(new C()));
console.log("allowed", allowed(new A()), allowed(new C()));
console.log("fallback", fallback(new A()), fallback(new C()));
console.log("truthy", truthy(new A()), truthy(new C()));
console.log("optional", optional(new A()), optional(new B()), optional());
console.log("optionalMixed", optionalMixed(new A()), optionalMixed(new C()), optionalMixed(undefined));
console.log("optionalChain", optionalChain(new A()), optionalChain(new C()), optionalChain(undefined));
console.log("chainedArguments", chainedArguments(new A()), chainedArguments(new C()), chainedArguments(undefined));
console.log("chainedBoth", chainedBoth(new A()), chainedBoth(new B()), chainedBoth(undefined));
console.log("chainedShape", chainedShape(new A()), chainedShape({ n: 1, get v() { return 3; } }), chainedShape(undefined));
console.log("shapes", shapes({ n: 1, get v() { ticks += 5; return ticks; } }), shapes({ n: 3, v: 4, more: true }));
console.log("pick", pick().v, picks);
console.log("shaped", shaped(new A()), shaped({ n: 1, v: 2 }));
console.log("bounded", bounded(new A()), bounded(new C()));
console.log("boundedBoth", boundedBoth(new A()), boundedBoth(new B()));
console.log("inherited", inherited(new D()), inherited(new E()));
console.log("threeArms", threeArms(new A()), threeArms(new B()), threeArms(new C()));
console.log("joined", joined(new A()), joined(new Text()));
console.log("sometimes", sometimes(new Maybe()), sometimes(new C()));
console.log("pattern", pattern(new A()), pattern(new C()));
console.log("listed", listed([new A(), new C()]));
console.log("called", called(new M()), called(new N()));
console.log("held", held(new M()), held(new N()));
console.log("guarded", guarded(new A()), guarded(new C()));
console.log("loop", loop(new A()), loop(new C()));
