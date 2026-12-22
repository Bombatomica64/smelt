// A generic function or method read as a value, through an interface, a bound or
// a table, still knows which absent value it is given.
interface Shower { show<T>(v: T): string; }
interface Narrow { show(v: number | null): string; }
class A implements Shower { tag = "a"; show<T>(v: T): string { return this.tag + String(v) + typeof v; } }
function bound<S extends Shower>(s: S, n: number | null): string { return s.show(n); }
function narrow(s: Narrow, n: number | null): string { return s.show(n); }
class St { static say<T>(v: T): string { return "St" + String(v); } static both<T>(v: T): string { return "both" + String(v) + typeof v; } }
class Su extends St { static say<T>(v: T): string { return "Su" + String(v); } }
function str<T>(v: T): string { return String(v); }
const n: number | null = null; const u: number | undefined = undefined;
const a = new A();
const m = a.show.bind(a);
console.log(bound(a, n), narrow(a, n), narrow({ show: (v) => String(v) }, n), m(n));
console.log(St.say(n), Su.say(n), Su.both(n), Su.both(u), [n, 1].map((x) => St.say(x)).join());
const f: (v: number | null) => string = str; const g: (v: number | null) => string = (v) => str(v); const table = { f: str, g };
console.log(f(n), g(n), table.f(n), table.g(n), table.f(u));
async function later<T>(v: T): Promise<string> { await Promise.resolve(); return String(v) + typeof v; }
async function chain<T>(v: T): Promise<string> { const s = await later(v); return s + (v === null ? "N" : "-"); }
chain(n).then((x) => console.log(x)).then(() => chain(u)).then((x) => console.log(x));
class Many { all<T>(...xs: T[]): string { return xs.map((x) => String(x)).join() + JSON.stringify(xs); } static of<T>(xs: T[]): string { return JSON.stringify(xs); } }
console.log(new Many().all(n, 1), Many.of([n]), Many.of<(number | null)[]>([[n]]), Many.of([{ a: n }]), Many.of(new Array<number | null>(n, 2)));
