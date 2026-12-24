interface Row { n: number }
class Store { read(r: Row): number { return r.n; } }
const r: Row = { n: 1 }; const s: any = new Store();
console.log(s.read(r));
