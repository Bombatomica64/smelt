class P { base = 1; static made(a: number): number { const h = (): number => a; a = a + 2; return h(); } }
console.log(P.made(5));
