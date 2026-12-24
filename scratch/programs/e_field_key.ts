class Q { constructor(public h: H) {} toString(): string { this.h.n += 1; return 'k'; } }
class H { n = 1; q: Q; constructor() { this.q = new Q(this); } }
const h = new H(); const r: Record<string, number> = { k: 4 }; console.log(r[String(h.q)], h.n);
