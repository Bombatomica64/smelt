class Q { m(h: H): number { return h.n + 1; } } class H { get n() { return 1; } } console.log(new Q().m(new H()));
