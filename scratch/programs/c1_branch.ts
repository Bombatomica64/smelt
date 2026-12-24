function g(): void { const f = (a: number): number => { for (let i = 0; i < 2; i++) { if (i > 0) { a++; } } const h = (b: number): number => a + b; return h(0); }; console.log(f(5)); } g();
