class Q { m(h: H<number>): number { h.n += 1; return h.n + h.xs.length + h.v; } } class H<T> { n = 1; xs: T[] = []; constructor(public v: T) {} } console.log(new Q().m(new H(4)));
