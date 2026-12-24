class Q { constructor(public h: H) {} toJSON(): string { this.h.n += 1; return 'j'; } }
class H { n = 1; q?: Q; }
const h = new H(); h.q = new Q(h); console.log(JSON.stringify(h.q), h.n);
