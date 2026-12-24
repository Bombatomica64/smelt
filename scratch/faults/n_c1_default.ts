function g(): void { const f = (a: number = 3): number => { const h = (): number => a; a = a + 1; return h(); }; console.log(f(5), f()); } g();
