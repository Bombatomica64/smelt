function g(): void { const f = (): number => { try { console.log(2); } catch (e) { throw new Error('x'); } finally { return 1; } }; console.log(f()); }
g();
