// Callable interfaces named above their declaration.
function main(): void { console.log(use(f, 5), held.call(7), new Box(f).run(2), pick(true)(3), twice(held)); }
function use(call: Call, x: number): string { return call.name + call(x); }
function pick(b: boolean): Call { return b ? f : g; }
function twice(h: { call: Call }): number { return h.call(h.call(1)); }
class Box { private readonly c: Call; constructor(c: Call) { this.c = c; } run(x: number): number { return this.c(x); } }
const f = function named(x: number): number { return x + 1; };
const g = (x: number): number => x * 2;
const held: { call: Call } = { call: f };
interface Call { (x: number): number; readonly name: string }
main(); const all: Call[] = [f, g]; console.log(all.map((c) => c.name + c(4)), all[0] === f);
type Nested = { inner: Held2 }[];
type Held2 = { call: Named };
interface Named { (o: Opts): string; readonly length: number }
type Opts = { n: Id }; type Id = number;
const nested: Nested = [{ inner: { call: (o) => "n" + o.n } }];
function read(n: Nested): string { return n.map((h) => h.inner.call({ n: 5 }) + h.inner.call.length).join(); }
console.log(read(nested), nested[0]!.inner.call({ n: 6 }));
