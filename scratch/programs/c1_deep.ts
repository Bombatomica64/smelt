function g(): void { const f = (a: number): number => { const h = (): (() => number) => (): number => a; const k = h(); a = a + 1; return k(); }; console.log(f(5)); } g();
