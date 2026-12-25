// A method of a generic instance inside a generic function.
class Gen<T> { constructor(readonly v: T, readonly bad: boolean) {} get(): T { if (this.bad) throw new Error("gen"); return this.v; } }
function a<T>(g: Gen<T>): string { try { const r: T | undefined = g.get(); return `${r}`; } catch (e) { return "in " + (e as Error).message; } }
function b<T>(g: Gen<T> | undefined): string { const r = g?.get(); return `${r}`; }
function c<T>(g: Gen<T>): string { const r: T | undefined = g.get(); return `${r}`; }
console.log(a(new Gen("x", false)), a(new Gen(1, true)), b(new Gen(2, false)), b<number>(undefined), c(new Gen(true, false)), b(new Gen<number | undefined>(undefined, false)));
