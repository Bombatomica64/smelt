class Q { m(h: H): number { return h.f(2) + 1; } } class H { f: (x: number) => number = (x) => x + 1; } console.log(new Q().m(new H()));
