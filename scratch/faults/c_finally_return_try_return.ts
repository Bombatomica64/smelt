function g(): void { const f = (): number => { try { return 1; } catch (e) { throw new Error('x'); } finally { return 2; } }; console.log(f()); }
g();
