class Q { constructor(public h: H) {} toString(): string { this.h.n += 1; return 'q' + this.h.n; } }
class H { n = 1; q: Q; r: Q[] = []; constructor() { this.q = new Q(this); } }
const h = new H(); console.log(`${h.q}-${h.q}`, h.n);
