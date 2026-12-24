class Q { constructor(public h: H) {} toString(): string { this.h.n += 1; return 'q' + this.h.n; } }
class H { n = 1; q: Q; r: Q[] = []; constructor() { this.q = new Q(this); } }
function g(a: H, b: H): string { return String(a.q) + b.n; }
const h = new H(); console.log(g(h, h));
