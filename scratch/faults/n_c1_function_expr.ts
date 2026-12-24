function g(): void { const f = function (a: number): number { const h = (): number => a; a = a + 1; return h(); }; console.log(f(5)); } g();
