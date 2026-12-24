class Q { constructor(public h: H) {} toString(): string { this.h.s = 'z'; return 'q'; } }
class H { s = 'a'; q: Q; constructor() { this.q = new Q(this); } }
const h = new H(); h.s = String(h.q); console.log(h.s);
