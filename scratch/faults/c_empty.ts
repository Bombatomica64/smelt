function g(): void { const f = (): number => { try { } catch (e) { throw new Error('x'); } return 1; }; console.log(f()); }
g();
