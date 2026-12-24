function g(): void { const f = (a: number): number => { try { if (a > 0) { throw new Error('t'); } } catch (e) { throw new Error('x'); } finally { if (a < 2) { return a; } } return 9; }; console.log(f(0), f(1)); try { f(2); } catch (e) { console.log((e as Error).message); } }
g();
