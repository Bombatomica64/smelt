interface Row { n: number }
class Store { rows: Row[] = []; push(r: Row): number { this.rows.push(r); return this.rows.length; } }
function use(s: any, r: Row): unknown { return s.push(r); }
const s = new Store(); const r: Row = { n: 1 };
const same: unknown = r; console.log(use(s, r), s.rows.length, same === r);
