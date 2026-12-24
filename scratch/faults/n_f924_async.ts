class P { base = 1; async later(a: number): Promise<number> { const h = (): number => a; a = a + 3; await null; a++; return h(); } }
new P().later(5).then((n) => console.log(n));
