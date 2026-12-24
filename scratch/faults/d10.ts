class Q { m(h: H): number { h.n += 1; return h.n; } } class H { constructor(readonly s: string, public n = 1) {} } console.log(new Q().m(new H('a')));
