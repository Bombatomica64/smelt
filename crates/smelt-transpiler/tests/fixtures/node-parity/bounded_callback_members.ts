// A generic function bounded by a class or an interface calls a method that
// takes a callback.
class Emitter {
  hits: string[] = [];
  kept: ((at: Emitter) => void) | null = null;
  each(visit: (at: Emitter) => void): Emitter { visit(this); return this; }
  keep(visit: (at: Emitter) => void): void { this.kept = visit; }
  replay(): void { if (this.kept) this.kept(this); }
  count(test: (hit: string, index: number) => boolean): number { return this.hits.filter((h, i) => test(h, i)).length; }
}
class Socket extends Emitter {
  state = "idle";
  override count(test: (hit: string, index: number) => boolean): number { return super.count(test) + 100; }
}
function run<E extends Emitter>(e: E, name: string): E { e.each((at) => { at.hits.push(name); }); return e; }
function hold<E extends Emitter>(e: E): void { let n = 0; e.keep((at) => { n++; at.hits.push("kept" + n); }); e.replay(); e.replay(); }
function long<E extends Emitter>(e: E, least: number): number { return e.count((hit, i) => hit.length >= least && i >= 0); }
const s = new Socket(), p = new Emitter();
console.log(run(s, "a").state, run(s, "b") === s, run(p, "c").hits.join());
hold(s); hold(p);
console.log(s.hits.join(), p.hits.join(), long(s, 2), long(p, 2));
interface Source { size: number; walk(visit: (n: number) => boolean): number }
class Steps implements Source { size: number; constructor(size: number) { this.size = size; } walk(visit: (n: number) => boolean): number { let k = 0; for (let i = 0; i < this.size; i++) if (visit(i)) k++; return k; } }
function evens<S extends Source>(source: S): string { return `${source.size}:${source.walk((n) => n % 2 === 0)}`; }
const literal: Source = { size: 1, walk: (visit) => (visit(4) ? 7 : 8) };
console.log(evens(new Steps(5)), evens(literal));
function guarded<E extends Emitter>(e: E): string { try { e.each(() => { throw new Error("inside"); }); return "no"; } catch (error) { return (error as Error).message; } }
console.log(guarded(s), guarded(p));
