interface Row { n: number }
class Store { bump(r: Row): number { r.n += 1; return r.n; } }
const r: Row = { n: 1 }; const s: unknown = new Store();
console.log((s as { bump(r: unknown): unknown }).bump(r), r.n);
