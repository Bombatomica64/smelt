class H { seen = 0; method(a: number): number { const h = (): number => { this.seen++; return a + this.seen; }; a = a + 1; return h(); } }
const h = new H(); const o = h; console.log(h.method(5), o.seen);
