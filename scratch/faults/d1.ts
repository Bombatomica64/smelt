class Q { h: H; constructor(h: H) { this.h = h; } m(): number { this.h.n += 1; return this.h.n; } } class H { n = 1; } console.log(new Q(new H()).m());
