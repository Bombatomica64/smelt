function g(): void { const f = (): number => { try { return 4; } catch (e) { throw new Error('x'); } }; console.log(f()); }
g();
