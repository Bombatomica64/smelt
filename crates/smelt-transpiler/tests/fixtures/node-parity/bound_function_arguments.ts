// A bound function (`f.bind(self, ..)`): spread arguments, throws, promises, methods.
function add(a: number, b = 1): number { return a + b; }
const pair: [number, number] = [1, 2];
const p1 = add.bind(null, ...pair);
console.log(p1(), p1.length);
function rest(a: string, ...more: (string | number)[]): string { return a + ":" + more.join(","); }
const xs: (string | number)[] = ["x", 2];
const p2 = rest.bind(null, "k", ...xs);
console.log(p2(), p2("y"), p2.length);
const r1 = rest.bind(null, "a", 1);
console.log(r1("b", 2), [r1("z"), r1()].join());
async function slow(a: number, ...b: number[]): Promise<number> { return a + b.length; }
const s = slow.bind(null, 1, 2);
s(3, 4).then((v) => console.log(v, s.length, s.name));
function thrower(a: number, ...b: number[]): number { if (b.length > 1) throw new Error("many " + a); return a; }
const t = thrower.bind(null, 7, 1);
try { console.log(t()); console.log(t(2)); } catch (e) { console.log((e as Error).message); }
function maybe(f?: (a: number, b: number) => number): number { return f ? f.bind(null, 1).length : -1; }
console.log(maybe(), maybe(add), maybe((a, b) => a * b));
class Hold { f: (a: number, b: number) => number; constructor(f: (a: number, b: number) => number) { this.f = f; } get(): (b: number) => number { return this.f.bind(this, 2); } }
console.log(new Hold(add).get().length, new Hold((a, b) => a * b).get().length, new Hold(add).get()(5), new Hold(add).get().name);
function wrap(...args: unknown[]): unknown { return args.length; }
const w = wrap.bind(null, 1, "2");
console.log(w(), w(3, 4), w.length, w.name);
const fmt = Math.max.bind(null, 3);
console.log(fmt(9), fmt(1), fmt.length, fmt.name);
class Words { base = 10; many(a: number, ...r: number[]): number { return this.base + a + r.length; } words(...w: string[]): string { return w.join("-") + this.base; } }
const holder = new Words();
const manyOf = holder.many;
const viaArrow: (a: number, ...r: number[]) => number = (a, ...r) => holder.many(a, ...r);
console.log(viaArrow(1, 2, 3), typeof manyOf);
const wordsOf = holder.words.bind(holder);
console.log(wordsOf("a", "b"), wordsOf());
