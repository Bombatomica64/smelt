class P { base = 1; *steps(a: number): Generator<number> { const h = (): number => a; a = a + 4; yield h(); a++; yield h(); } }
console.log([...new P().steps(5)].join());
