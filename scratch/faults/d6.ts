class Q { h: H; constructor(h: H) { this.h = h; } m(): string { return this.h.s.toUpperCase() + this.h.xs.length; } } class H { s = 'a'; xs = [1]; } console.log(new Q(new H()).m());
