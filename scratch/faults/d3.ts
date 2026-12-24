class Q { m(h: H): number { return h.n + 1; } } class H { n = 1; q: Q | null = null; } console.log(new Q().m(new H()));
