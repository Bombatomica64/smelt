function g(): void { const f = (a: string): string => { const h = (): string => a; a = a + '!'; a += '?'; return h(); }; console.log(f('x')); } g();
