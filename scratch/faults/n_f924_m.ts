class P { base = 1; method(a: number): number { const h = (): number => a; a = a + 1; return h(); } }
console.log(new P().method(5));
