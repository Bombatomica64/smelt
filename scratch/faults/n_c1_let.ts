function g(): void { const f = (s: number): number => { let a = s; const h = (b: number): number => a; a = a + 1; return h(0); }; console.log(f(5)); } g();
