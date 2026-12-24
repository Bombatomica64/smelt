function g(): void { const f = (a: number): number => { const h = (b: number): number => a; a = a + 1; return h(0); }; console.log(f(5)); } g();
