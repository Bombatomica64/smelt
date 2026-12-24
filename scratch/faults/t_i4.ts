class Q { m(h: H): number { h.n += 1; return h.n; } } class B { n = 2; } class H extends B { z = 1; } console.log(new Q().m(new H()));
