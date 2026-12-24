class Q { m(h: H): number { h.n += 1; return h.n; } } class B { n: number = 2; } class H extends B { } console.log(new Q().m(new H()));
