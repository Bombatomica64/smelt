// A literal getter that writes its own object, at a record slot and at a union of records.
export {};
interface HasNext { n: number; v: number; }
interface HasMore { n: number; v: number; more: boolean; }
class A { n = 0; get v(): number { this.n += 1; return this.n; } }
function attempt(name: string, run: () => string): void { try { console.log(name, run()); } catch (error) { console.log(name, "threw", (error as Error).message); } }
function one(x: HasNext): string { const a = x.n; const b = x.v; return `${a} ${b} ${x.n}`; }
function two(x: HasNext | HasMore): string { const a = x.n; const b = x.v; return `${a} ${b} ${x.n}`; }
function mixed(x: A | HasNext): string { const a = x.n; const b = x.v; return `${a} ${b} ${x.n}`; }
attempt("one plain", () => one({ n: 1, get v() { return 3; } }));
attempt("one this", () => one({ n: 1, get v() { this.n += 1; return this.n; } }));
attempt("two plain", () => two({ n: 1, get v() { return 3; } }));
attempt("two this", () => two({ n: 1, get v() { this.n += 1; return this.n; } }));
attempt("mixed plain", () => mixed({ n: 1, get v() { return 3; } }));
attempt("mixed this", () => mixed({ n: 1, get v() { this.n += 1; return this.n; } }));
const kept: HasNext = { n: 1, get v() { this.n += 1; return this.n; } };
attempt("kept this", () => one(kept));
