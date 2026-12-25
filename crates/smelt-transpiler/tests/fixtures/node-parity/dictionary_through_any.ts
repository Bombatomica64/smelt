// An object of one value type, handed to a method and to a function through `any`.
class J { run(names: string[], more: { n: number }): number { more.n++; names.push("z"); return names.length; } }
const s: any = new J(); const m = { n: 0 }; const names: string[] = []; for (const k in m) names.push(k);
s.run(names, m); console.log(m.n, names.join()); const f = (x: { n: number }): void => { x.n = 9; }; const g: any = f; g(m); console.log(m.n);
interface Job { run(names: string[], more: { n: number }): Promise<number>; done(f: (n: number) => void): void; }
class Runner implements Job { async run(names: string[], more: { n: number }): Promise<number> { if (names.length > 1) throw new Error("many"); more.n++; return names.length; } done(f: (n: number) => void): void { f(7); } }
const lit: Job = { run: async (names, more) => { more.n += 10; return names.length * 2; }, done: (f) => f(8) };
async function go<S extends Job>(s: S | undefined, names: string[]): Promise<string> { const m = { n: 0 }; try { const r = await s?.run(names, m); s?.done((n) => { m.n += n; }); return `${r} ${m.n}`; } catch (e) { return "in " + (e as Error).message; } }
async function now<S extends Job>(s: S, names: string[]): Promise<string> { const m = { n: 0 }; const r = await s.run(names, m); s.done((n) => { m.n += n; }); return `${r} ${m.n}`; }
void (async () => { console.log(await go(new Runner(), ["a"]), await go(lit, ["a"]), await go(undefined, []), await go(new Runner(), ["a", "b"]), await now(lit, []), await now(new Runner(), [])); })();
