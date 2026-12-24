class Q { m(h: H): number { h.n += 1; return h.n + h.k; } } class B { k = 2; } class H extends B { n = 1; } console.log(new Q().m(new H()));
