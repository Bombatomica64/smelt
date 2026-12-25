// What `receiver?.method(..)` answers, and when its arguments run.
let runs = 0; const arg = (n: number): number => { runs++; return n; };
class A { constructor(readonly k: number) {} at(n: number): number | undefined { if (n > 5) throw new Error("A" + n); return n ? n + this.k : undefined; } nothing(n: number): void { if (n > 5) throw new Error("void"); } id<T>(x: T): T { if (this.k > 5) throw new Error("id"); return x; } any(x: unknown): unknown { if (this.k > 5) throw new Error("any"); return x; } either(n: number): string | number { if (n > 5) throw new Error("either"); return n ? "s" : 1; } async later(n: number): Promise<number> { if (n > 5) throw new Error("later"); return n; } }
class B { at(n: number): number | undefined { return n * 100; } nothing(n: number): void { runs += n; } }
class Gen<T> { constructor(readonly v: T, readonly bad: boolean) {} get(): T { if (this.bad) throw new Error("gen"); return this.v; } }
interface Has { at(n: number): number | undefined }
const t = (f: () => unknown): string => { try { return String(f()); } catch (e) { return "outer " + (e as Error).message; } };
function cls(a: A | undefined, n: number): string { try { const r = a?.at(arg(n)); a?.nothing(n); return `${r} ${a?.id("x")} ${a?.any(3)} ${a?.either(n)}`; } catch (e) { return "in " + (e as Error).message; } }
function uni(a: A | B | null, n: number): string { try { const r = a?.at(arg(n)); a?.nothing(n); return `${r}`; } catch (e) { return "in " + (e as Error).message; } }
function par<S extends Has>(a: S | undefined, n: number): string { const r = a?.at(arg(n)); return `${r} ${a?.at(n) ?? "none"}`; }
function gen<T>(g: Gen<T> | undefined): string { try { return `${g?.get()}`; } catch (e) { return "in " + (e as Error).message; } }
function lists(xs: number[] | undefined, s: string | undefined): string { xs?.push(arg(1)); return `${xs?.length} ${s?.padStart(arg(4), "-")} ${xs?.map((x) => x + arg(1))}`; }
console.log(cls(new A(1), 2), cls(undefined, 2), cls(new A(1), 7), cls(new A(9), 1), runs);
console.log(uni(new A(1), 2), uni(new B(), 2), uni(null, 2), uni(new A(1), 7), runs);
console.log(par(new A(1), 0), par(new B(), 1), par<B>(undefined, 1), runs, t(() => par(new A(1), 8)));
console.log(gen(new Gen("g", false)), gen(new Gen(1, true)), gen<number>(undefined), gen(new Gen<number | undefined>(undefined, false)));
console.log(lists([5], "a"), runs, lists(undefined, undefined), runs);
async function as1(a: A | undefined, n: number): Promise<string> { try { return String(await a?.later(arg(n))); } catch (e) { return "in " + (e as Error).message; } }
void (async () => { console.log(await as1(new A(1), 1), await as1(undefined, 1), await as1(new A(1), 6), runs); })();
