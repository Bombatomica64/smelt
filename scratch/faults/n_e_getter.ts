class H { n = 1; get up(): number { this.n += 1; return this.n; } }
function add(a: number, b: number, c: number): string { return [a, b, c].join(); }
const h = new H(); console.log(add(h.n, h.up, h.n), h.n);
