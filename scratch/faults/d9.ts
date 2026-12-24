class Q { m(h: H): number { h.n += 1; return h.n; } } class H { constructor(public n: number) {} } console.log(new Q().m(new H(1)));
