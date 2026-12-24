class Q { m(h: H): number { h.n += 1; return h.n; } } const H = class { n = 1; }; type H = InstanceType<typeof H>; console.log(new Q().m(new H()));
