function g(): void { const f = (a: number): number => { try { if (a > 0) { throw new Error('t'); } } finally { return a; } }; console.log(f(0), f(1)); }
g();
