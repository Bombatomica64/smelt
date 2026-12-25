// An error thrown by a class method called through an interface.
interface Work { run(n: number): Promise<number>; each(f: (n: number) => void): void; many(n: number): number[]; self(n: number): Work; name: string }
class A implements Work { name = "a"; async run(n: number): Promise<number> { if (n > 1) throw new Error("run" + n); return n; } each(f: (n: number) => void): void { f(1); throw new Error("each"); } many(n: number): number[] { if (n > 1) throw new TypeError("many"); return [n]; } self(n: number): Work { if (n > 1) throw new Error("self"); return this; } }
abstract class Base { abstract go(n: number): string; call(n: number): string { try { return this.go(n); } catch (e) { return "base " + (e as Error).message; } } }
class D extends Base { go(n: number): string { if (n > 1) throw new RangeError("D"); return "d" + n; } }
interface Pick { go: (n: number) => string }
class F { go: (n: number) => string = (n) => { if (n > 1) throw new Error("F"); return "f" + n; }; }
const t = (f: () => unknown): string => { try { return String(f()); } catch (e) { return `${(e as Error).name}:${(e as Error).message}`; } };
function use(w: Work): string { let seen = 0; return [t(() => w.many(1)), t(() => w.many(2)), t(() => w.each((n) => { seen += n; })), seen, t(() => w.self(1).name), t(() => w.self(2).name)].join(" "); }
function pick(p: Pick): string { return t(() => p.go(1)) + " " + t(() => p.go(2)); }
const all: Work[] = [new A()]; for (const w of all) console.log(use(w));
console.log(new D().call(1), new D().call(2), pick(new D()), pick(new F()));
const b: Base = new D(); console.log(t(() => b.go(2)), t(() => b.call(3)));
void (async () => { const w: Work = all[0]; console.log(await w.run(1)); try { await w.run(2); } catch (e) { console.log("caught " + (e as Error).message); } w.run(5).catch((e: Error) => console.log("later " + e.message)); })();
