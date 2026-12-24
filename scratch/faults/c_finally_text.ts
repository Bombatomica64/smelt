function g(): void { const f = (a: string): string => { try { console.log(a); } catch (e) { throw new Error('x'); } finally { return a + '!'; } }; console.log(f('q')); }
g();
