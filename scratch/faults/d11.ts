class Q { m(h: H): number { h.f = (x) => x; return h.f(2) + h.g(3); } } class H { f = (x: number) => x + 1; g: (x: number) => number = (x) => x + 2; } console.log(new Q().m(new H()));
