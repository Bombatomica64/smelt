function g(): void { const f = (a: number): number => { try { if (a > 0) { throw new Error('t'); } } catch (e) { throw new Error('x'); } finally { return a; } }; console.log(f(0), f(1)); }
g();
