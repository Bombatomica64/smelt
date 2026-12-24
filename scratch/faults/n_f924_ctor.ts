class H { seen = 0; constructor(a: number) { const h = (): number => a; a = a + 5; this.seen = h(); } }
console.log(new H(5).seen);
