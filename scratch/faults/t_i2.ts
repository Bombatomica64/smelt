class Q { m(h: H): number { return h.n + 1; } } class B { n = 2; } class H extends B { } console.log(new Q().m(new H()));
