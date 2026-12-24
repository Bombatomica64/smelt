function g(): void { const f = ([a, b]: [number, number]): number => { const h = (): number => a * 10 + b; a = a + 1; b += 1; return h(); }; console.log(f([5, 6])); } g();
