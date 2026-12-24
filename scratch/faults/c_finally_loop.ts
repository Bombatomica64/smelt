function g(): void { const f = (): number => { let n = 0; for (let i = 0; i < 3; i++) { try { n++; } catch (e) { throw new Error('x'); } finally { continue; } } return n; }; console.log(f()); }
g();
