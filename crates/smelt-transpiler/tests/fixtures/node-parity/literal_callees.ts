// A literal takes the type of the parameter the call fills: of a method of a generic class
// at its type arguments, of the overload the call picks, and of the member it is called
// through where the callee is reached by an interface, a base class or a union.
interface P { name: string; note?: string }
class Box<V> {
  kept: V[] = [];
  put(e: { v: V; at: number }): string { this.kept.push(e.v); return `${JSON.stringify(e.v)}@${e.at}`; }
  list(vs: V[]): number { this.kept.push(...vs); return vs.length; }
  pair(p: [V, number]): string { return `${JSON.stringify(p[0])}/${p[1]}`; }
}
const nb = new Box<number>(); const pb = new Box<P>(); const ob = new Box<P | undefined>();
console.log(nb.put({ v: 1, at: 2 }), nb.list([1, 2, 3]), nb.pair([4, 5]), nb.kept.join());
console.log(pb.put({ v: { name: "a" }, at: 2 }), pb.list([{ name: "b", note: "n" }]), pb.pair([{ name: "c" }, 5]), pb.kept.length);
console.log(ob.put({ v: undefined, at: 2 }), ob.put({ v: { name: "z" }, at: 3 }), ob.list([undefined, { name: "q" }]));
class Sub extends Box<string> { twice(v: string): string { return this.put({ v, at: 1 }) + super.put({ v: v + v, at: 2 }); } }
console.log(new Sub().twice("x"));
function viaGeneric<T>(b: Box<T>, v: T): string { return b.put({ v, at: 9 }); }
console.log(viaGeneric(nb, 7));
class Over {
  f(a: { k: string }): string; f(a: { n: number }): number;
  f(a: { k?: string; n?: number }): string | number { return a.k !== undefined ? `k${a.k}` : (a.n ?? 0) + 1; }
  g(a: { x: number }): string; g(a: string[]): string;
  g(a: any): string { return JSON.stringify(a) + Object.keys(a).join(); }
  h(a: P): string; h(a: P, b: number): string;
  h(a: P, b = 3): string { return a.name + b; }
}
const o = new Over();
console.log(o.f({ k: "a" }), o.f({ n: 2 }), o.g({ x: 1 }), o.g(["a", "b"]), o.h({ name: "h" }), o.h({ name: "h" }, 1));
class Gen { wrap<T>(b: { v: T; n: number }): T { return b.v; } both<A, B>(x: { a: A; b: B }): [A, B] { return [x.a, x.b]; } }
const g = new Gen();
console.log(g.wrap({ v: 1, n: 1 }) + 1, g.wrap({ v: "s", n: 1 }).length, g.both({ a: 1, b: "q" }).join());
interface Opt { a: number; b?: string }
interface Wide { a: number; b?: string; c?: number }
interface Sink { take(o: Opt): string }
class Root { take(o: Opt): string { return `base ${o.a} ${o.b}`; } }
class More extends Root { take(o: Wide): string { return `more ${o.a} ${o.b} ${o.c} ${Object.keys(o).join()}`; } }
class Any extends Root { take(o: any): string { return `any ${JSON.stringify(o)} ${Object.keys(o).join()}`; } }
class Un implements Sink { take(o: Opt | string): string { return typeof o === "string" ? o : `un ${o.a} ${o.b}`; } }
class Loose implements Sink { take(o: unknown): string { return `loose ${JSON.stringify(o)}`; } }
const all: Root[] = [new Root(), new More(), new Any()];
for (const b of all) console.log(b.take({ a: 1 }), "|", b.take({ a: 1, b: "x" }));
const sinks: Sink[] = [new Root(), new More(), new Any(), new Un(), new Loose()];
for (const s of sinks) console.log(s.take({ a: 1 }), "|", s.take({ a: 2, b: "y" }));
class L { go(o: { a: number; l: string }): string { return `L${o.a}${o.l}`; } }
class R { go(o: { a: number; r?: number; l: string }): string { return `R${o.a}${o.r}${o.l}`; } }
function pick(n: number): L | R { return n > 0 ? new L() : new R(); }
console.log(pick(1).go({ a: 1, l: "l" }), pick(0).go({ a: 1, l: "l" }));
abstract class Ab { abstract run(o: Opt): string; go(): string { return this.run({ a: 5 }) + this.run({ a: 5, b: "q" }); } }
class Im extends Ab { run(o: Wide): string { return `im ${o.a} ${o.b} ${o.c}`; } }
console.log(new Im().go());
const rec: { take: (o: Opt) => string } = { take: (o) => `rec ${o.a} ${o.b}` };
console.log(rec.take({ a: 3 }));
