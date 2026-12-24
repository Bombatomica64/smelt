function g(): void { const f = (a: number): number => { let b = a; try { b = b + 1; } catch (e) { throw new Error('x'); } return b; }; console.log(f(1)); }
g();
