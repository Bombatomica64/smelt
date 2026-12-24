function g(): void { const f = (a: number): void => { try { if (a > 0) { throw new Error('t'); } } catch (e) { throw e; } finally { return; } }; f(0); f(1); console.log('ok'); }
g();
