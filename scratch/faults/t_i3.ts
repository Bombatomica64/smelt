class Q { m(h: H): number { return h.n + 1; } } class B { n: number = 2; } class H extends B { z = 1; } console.log(new Q().m(new H()));
