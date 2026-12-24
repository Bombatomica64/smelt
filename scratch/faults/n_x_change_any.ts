interface Row { n: number }
class Store { bump(r: Row): number { r.n += 1; return r.n; } }
const r: Row = { n: 1 }; const s: any = new Store();
console.log(s.bump(r), r.n);
