function g(): void { const f = (...xs: number[]): number => { const h = (): number => xs.length; xs = [1]; return h(); }; console.log(f(5, 6, 7)); } g();
