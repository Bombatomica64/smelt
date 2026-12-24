function g(): void { const f = (a: number, b: () => number = () => a): number => { a = a + 1; return b(); }; console.log(f(5)); } g();
