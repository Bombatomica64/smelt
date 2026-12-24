function g(): void { const f = (): number => { try { try { } catch (e) { throw new Error('x'); } } catch { return 2; } return 1; }; console.log(f()); }
g();
