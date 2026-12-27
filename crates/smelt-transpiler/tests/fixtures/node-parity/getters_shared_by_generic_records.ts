// A getter goes on with the object: another record type of a type parameter runs it anew at each read.
let runs = 0;
interface Box<T> { readonly held: T; n: number; }
interface Pack<T> { readonly held: T; n: number; tag?: string; }
function repack<T>(b: Box<T>): Pack<T> { return b; }
function unpack<T>(b: Pack<T>): Box<T> { return b; }
function text(k: number): Box<string> { const o: Box<string> = { n: k, get held(): string { runs += 1; return `v${this.n}`; } }; o.n += 1; return o; }
function count(k: number): Pack<number> { const o: Pack<number> = { n: k, get held(): number { runs += 1; return this.n * 10; } }; o.n += 1; return o; }
const b = text(1); const p = repack(b); const m = count(1); const u = unpack(m);
console.log(runs, p.held, runs, u.held, runs);
b.n = 5; m.n = 6;
console.log(p.held, u.held, b.held, m.held, runs);
